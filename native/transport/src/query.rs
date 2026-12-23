use searchdbpad_core::{
    wire::{self, Hit, QueryRequest, QueryResult, TotalRelation},
    ErrorCode as Code, Operation as Op,
};
use serde_json::Value;

use crate::codec::{error, from_json, public, to_json};
use crate::{Reply, Server};

type Check<T> = Result<T, Code>;

fn object(v: &Value) -> Check<wire::Object> {
    let wire::Value::Object(map) = from_json(v)? else {
        return Err(Code::ParseError);
    };
    Ok(map)
}

fn elastic_query(body: &Value) -> Check<()> {
    for (key, value) in body.as_object().ok_or(Code::InvalidRequest)? {
        let valid = match key.as_str() {
            "query" | "post_filter" => value.is_object(),
            "from" => value.is_u64(),
            "size" => value.as_u64().is_some_and(|n| n <= 10_000),
            "track_total_hits" => value == true || value.is_u64(),
            "sort" | "search_after" | "_source" | "timeout" | "min_score" | "terminate_after" => {
                true
            }
            _ => return Err(Code::UnsupportedCapability),
        };
        if !valid {
            return Err(Code::InvalidRequest);
        }
    }
    Ok(())
}

fn elastic_result(raw: &Value) -> Check<QueryResult> {
    if raw["timed_out"] == true {
        return Err(Code::Timeout);
    }
    if raw["_shards"]["failed"].as_u64().is_some_and(|n| n > 0) {
        return Err(Code::HttpError);
    }
    let data = &raw["hits"];
    let total = &data["total"];
    let (total, mut total_relation) = if let Some(n) = total.as_u64() {
        (n, TotalRelation::Eq)
    } else {
        let n = total["value"].as_u64().ok_or(Code::ParseError)?;
        let relation = match total["relation"].as_str() {
            Some("gte") => TotalRelation::Gte,
            Some("eq") => TotalRelation::Eq,
            _ => return Err(Code::ParseError),
        };
        (n, relation)
    };
    if raw["terminated_early"] == true {
        total_relation = TotalRelation::Gte;
    }
    let mut hits = vec![];
    for row in data["hits"].as_array().ok_or(Code::ParseError)? {
        let id = row["_id"].as_str().ok_or(Code::ParseError)?.to_owned();
        let fields = if row["_source"].is_null() {
            wire::Object::new()
        } else {
            object(&row["_source"])?
        };
        let sort_values = match row.get("sort") {
            None => None,
            Some(v) => {
                let wire::Value::Array(sort) = from_json(v)? else {
                    return Err(Code::ParseError);
                };
                Some(sort)
            }
        };
        hits.push(Hit {
            id: Some(id),
            fields,
            sort_values,
        });
    }
    Ok(QueryResult {
        took: raw["took"].as_u64().ok_or(Code::ParseError)?,
        total,
        total_relation,
        hits,
    })
}

// Repeated fq values are emitted in the original order. There is no qt,
// arbitrary parameter passthrough, JSON request override or update path.
fn solr_params(body: &Value) -> Check<Vec<(String, String)>> {
    let mut params = vec![("wt".into(), "json".into())];
    for (key, v) in body.as_object().ok_or(Code::InvalidRequest)? {
        match key.as_str() {
            "start" | "rows" => {
                let n = v.as_u64().ok_or(Code::ParseError)?;
                if key == "rows" && n > 10_000 {
                    return Err(Code::ParseError);
                }
                params.push((key.clone(), n.to_string()));
            }
            "q" | "sort" | "fl" | "df" | "fq" => {
                let append = |v: &Value| {
                    let text = v.as_str().ok_or(Code::ParseError)?;
                    if text.contains("{!") || (key == "fl" && text.contains('[')) {
                        return Err(Code::UnsupportedCapability);
                    }
                    Ok((key.clone(), text.to_owned()))
                };
                if key == "fq" && v.is_array() {
                    for item in v.as_array().unwrap() {
                        params.push(append(item)?);
                    }
                } else {
                    params.push(append(v)?);
                }
            }
            _ => return Err(Code::UnsupportedCapability),
        }
    }
    for (key, v) in [("q", "*:*"), ("rows", "20"), ("start", "0")] {
        if body.get(key).is_none() {
            params.push((key.into(), v.into()));
        }
    }
    Ok(params)
}

fn solr_result(raw: &Value, unique_key: Option<&str>) -> Check<QueryResult> {
    let data = &raw["response"];
    let mut hits = vec![];
    for doc in data["docs"].as_array().ok_or(Code::ParseError)? {
        let id = unique_key.and_then(|key| match &doc[key] {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        });
        hits.push(Hit {
            id,
            fields: object(doc)?,
            sort_values: None,
        });
    }
    let partial = raw["responseHeader"]["partialResults"] == true || data["numFoundExact"] == false;
    Ok(QueryResult {
        took: raw["responseHeader"]["QTime"].as_u64().unwrap_or_default(),
        total: data["numFound"].as_u64().ok_or(Code::ParseError)?,
        total_relation: if partial {
            TotalRelation::Gte
        } else {
            TotalRelation::Eq
        },
        hits,
    })
}

impl Server {
    pub(crate) async fn query(&self, request: &QueryRequest) -> Reply {
        let fail = |code| error(code, Op::Query);
        let body = request
            .checked_query(&self.metadata, &self.manifest)
            .map_err(public)?;
        let body = to_json(wire::Value::Object(body.clone()));
        let name = request
            .context()
            .resource_name
            .as_deref()
            .ok_or_else(|| fail(Code::InvalidRequest))?;
        self.resource(name)?;
        let result = if self.solr() {
            let params = solr_params(&body).map_err(fail)?;
            let req = self.get(&format!("/{name}/select")).query(&params);
            let unique_key = self.unique_keys.lock().unwrap().get(name).cloned();
            let raw = self.send(req, Op::Query).await?;
            solr_result(&raw, unique_key.as_deref())
        } else {
            elastic_query(&body).map_err(fail)?;
            let raw = self.send(self.search(name, &body), Op::Query).await?;
            elastic_result(&raw)
        }
        .map_err(fail)?;
        result.into_message(request).map(to_json).map_err(public)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn es_totals_ids_and_ordered_sort_values() {
        let mut body = json!({"took":3,"hits":{"total":123,"hits":[{"_id":"9007199254740993","sort":[2,"A"],"_source":{"note":null}}]}});
        let result = elastic_result(&body).unwrap();
        assert_eq!(result.total_relation, TotalRelation::Eq);
        assert_eq!(result.hits[0].id.as_deref(), Some("9007199254740993"));
        body["hits"]["total"] = json!({"relation":"gte","value":10000});
        assert_eq!(
            elastic_result(&body).unwrap().total_relation,
            TotalRelation::Gte
        );
        body["hits"]["hits"][0]["_source"]["count"] = json!(9007199254740993u64);
        assert!(elastic_result(&body).is_err());
    }

    #[test]
    fn query_keys_are_allowlisted() {
        assert!(elastic_query(&json!({"query":{"term":{"status":"failed"}},"size":20})).is_ok());
        assert!(elastic_query(&json!({"size":10001})).is_err());
        assert!(elastic_query(&json!({"update":true})).is_err());
        for bad in [
            json!({"qt":"/update"}),
            json!({"rows":-1}),
            json!({"fq":["ok",1]}),
            json!({"fl":"[subquery]"}),
        ] {
            assert!(solr_params(&bad).is_err());
        }
    }

    #[test]
    fn solr_keeps_multiple_filters_and_derives_id_only_from_schema() {
        let params = solr_params(&json!({"fq":["status:failed","lang:en"]})).unwrap();
        assert_eq!(params[1].1, "status:failed");
        assert_eq!(params[2].1, "lang:en");
        let body = json!({"response":{"numFound":1,"numFoundExact":false,"docs":[{"sku":"000777","id":1}]}});
        let result = solr_result(&body, Some("sku")).unwrap();
        assert_eq!(result.total_relation, TotalRelation::Gte);
        assert_eq!(result.hits[0].id.as_deref(), Some("000777"));
        assert!(solr_result(&body, None).unwrap().hits[0].id.is_none());
    }
}
