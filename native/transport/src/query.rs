use searchdbpad_core::{
    wire::{self, Hit, QueryRequest, QueryResult, TotalRelation},
    ErrorCode as Code, Operation as Op,
};
use serde_json::Value;

use crate::codec::{error, from_json, public, to_json};
use crate::{QueryCapture, Reply, Server};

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
    elastic_hits(raw, false)
}

fn elastic_hits(raw: &Value, allow_missing_id: bool) -> Check<QueryResult> {
    if raw["timed_out"] == true {
        return Err(Code::Timeout);
    }
    if raw["_shards"]["failed"].as_u64().is_some_and(|n| n > 0) {
        return Err(Code::HttpError);
    }
    if ["timed_out", "terminated_early"]
        .iter()
        .any(|k| raw.get(*k).is_some_and(|v| !v.is_boolean()))
        || raw["_shards"].get("failed").is_some_and(|v| !v.is_u64())
    {
        return Err(Code::ParseError);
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
        let id = match row.get("_id") {
            Some(Value::String(id)) => Some(id.clone()),
            None if allow_missing_id && row.is_object() => None,
            _ => return Err(Code::ParseError),
        };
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
            id,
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
pub(crate) fn solr_params(body: &Value) -> Check<Vec<(String, String)>> {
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

/// Solr 9 can report an exhausted limit as "omitted" with an empty page
/// when the handler does not return partial results. That is not a zero hit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SolrCount {
    Exact,
    LowerBound,
    Incomplete,
}

pub(crate) fn solr_count(raw: &Value) -> Check<SolrCount> {
    let exact = match raw["response"].get("numFoundExact") {
        None => true, // Older versions can omit this attribute.
        Some(Value::Bool(exact)) => *exact,
        _ => return Err(Code::ParseError),
    };
    match raw["responseHeader"].get("partialResults") {
        Some(Value::Bool(true)) => Ok(SolrCount::Incomplete),
        Some(Value::String(s)) if s == "omitted" => Ok(SolrCount::Incomplete),
        None | Some(Value::Bool(false)) => Ok(if exact {
            SolrCount::Exact
        } else {
            SolrCount::LowerBound
        }),
        _ => Err(Code::ParseError),
    }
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
    let count = solr_count(raw)?;
    Ok(QueryResult {
        took: raw["responseHeader"]["QTime"].as_u64().unwrap_or_default(),
        total: data["numFound"].as_u64().ok_or(Code::ParseError)?,
        total_relation: if count == SolrCount::Exact {
            TotalRelation::Eq
        } else {
            TotalRelation::Gte
        },
        hits,
    })
}

impl Server {
    pub(crate) async fn query(
        &self,
        request: &QueryRequest,
        capture: Option<&mut QueryCapture>,
    ) -> Reply {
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
        self.read_target(name)?;
        #[cfg(feature = "desktop")]
        if self.access.desktop {
            return self.extended(request, name, body, capture).await;
        }
        if capture.is_some() {
            return Err(fail(Code::UnsupportedCapability));
        }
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

#[cfg(feature = "desktop")]
pub(crate) fn desktop_filter(body: &Value) -> Check<()> {
    if crate::desktop::unresolved(body) {
        return Err(Code::InvalidRequest);
    }
    let mut core = Value::Object(serde_json::Map::new());
    for (key, value) in body.as_object().ok_or(Code::InvalidRequest)? {
        let ok = match key.as_str() {
            "aggs" | "aggregations" | "highlight" | "script_fields" | "suggest"
            | "runtime_mappings" | "collapse" | "rescore_query" => value.is_object(),
            "track_total_hits" => value.is_boolean() || value.is_u64(),
            "explain" | "profile" | "version" | "seq_no_primary_term" | "track_scores" => {
                value.is_boolean()
            }
            "fields" | "stored_fields" | "docvalue_fields" | "rescore" | "indices_boost"
            | "stats" | "knn" => value.is_object() || value.is_array() || value.is_string(),
            _ => {
                core[key] = value.clone();
                true
            }
        };
        if !ok {
            return Err(Code::InvalidRequest);
        }
    }
    elastic_query(&core)
}

// The desktop can show the original numeric token alongside a safe table
// projection. Change only integers that are exact in serde_json but unsafe
// on the V1 f64 boundary. Never use this transform on requests or mutations.
#[cfg(feature = "desktop")]
fn project_integers(data: &mut Value) -> bool {
    use searchdbpad_core::request::MAX_SAFE_INTEGER;
    match data {
        Value::Number(n)
            if n.as_u64().is_some_and(|v| v > MAX_SAFE_INTEGER)
                || n.as_i64()
                    .is_some_and(|v| v.unsigned_abs() > MAX_SAFE_INTEGER) =>
        {
            *data = Value::String(n.to_string());
            true
        }
        Value::Array(list) => list
            .iter_mut()
            .fold(false, |changed, v| project_integers(v) | changed),
        Value::Object(map) => map
            .values_mut()
            .fold(false, |changed, v| project_integers(v) | changed),
        _ => false,
    }
}

#[cfg(feature = "desktop")]
impl Server {
    async fn extended(
        &self,
        request: &QueryRequest,
        name: &str,
        mut body: Value,
        mut capture: Option<&mut QueryCapture>,
    ) -> Reply {
        let fail = |code| error(code, Op::Query);
        let mut extras = serde_json::Map::new();
        let mut highlights = Vec::new();
        let show_original = capture.is_some();
        let count = capture.as_ref().and_then(|out| out.min_exact_count);
        if let Some(threshold) = count {
            if !self.supports_count_preference() {
                return Err(fail(Code::UnsupportedCapability));
            }
            if !(1..=i32::MAX as u32).contains(&threshold) {
                return Err(fail(Code::InvalidRequest));
            }
        }
        let mut large_integer = false;
        let result = if self.solr() {
            let mut params = solr_params(&body).map_err(fail)?;
            if let Some(threshold) = count {
                params.push(("minExactCount".into(), threshold.to_string()));
            }
            let unique = self.unique_keys.lock().unwrap().get(name).cloned();
            let mut raw = self
                .read_json(
                    self.get(&format!("/{name}/select")).query(&params),
                    Op::Query,
                    capture.as_deref_mut().map(|out| &mut out.original),
                )
                .await?;
            if let Some(out) = capture {
                out.facts.partial_results =
                    solr_count(&raw).map_err(fail)? == SolrCount::Incomplete;
            }
            if let Some(docs) = raw["response"]["docs"].as_array_mut() {
                for d in docs {
                    // A Solr version is an opaque 64-bit token, never a JS number.
                    if let Some(version) = d.get_mut("_version_").filter(|v| v.is_number()) {
                        *version = Value::String(version.to_string());
                    }
                    if show_original {
                        large_integer |= project_integers(d);
                    }
                }
            }
            solr_result(&raw, unique.as_deref())
        } else {
            desktop_filter(&body).map_err(fail)?;
            if self.es6() {
                body.as_object_mut().unwrap().remove("track_total_hits");
            }
            let mut raw = self
                .read_json(
                    self.search(name, &body),
                    Op::Query,
                    capture.as_deref_mut().map(|out| &mut out.original),
                )
                .await?;
            let untracked = body["track_total_hits"] == false && raw["hits"]["total"].is_null();
            if let Some(out) = capture {
                out.facts.terminated_early = raw["terminated_early"] == true;
                out.facts.untracked = untracked;
            }
            if untracked {
                let returned = raw["hits"]["hits"]
                    .as_array()
                    .ok_or_else(|| fail(Code::ParseError))?
                    .len();
                // The number of rows returned is a conservative lower bound,
                // even with search_after. Do not invent an exact total.
                raw["hits"]["total"] = serde_json::json!({"value": returned, "relation": "gte"});
            }
            if let Some(hits) = raw["hits"]["hits"].as_array_mut() {
                for hit in hits {
                    if show_original {
                        large_integer |= project_integers(hit);
                    }
                    let mut fields = serde_json::Map::new();
                    for (key, dest) in [
                        ("_index", "index"),
                        ("_type", "type"),
                        ("_score", "score"),
                        ("highlight", "highlight"),
                        ("fields", "storedFields"),
                        ("inner_hits", "innerHits"),
                        ("_explanation", "explanation"),
                        ("_version", "version"),
                        ("_seq_no", "sequence"),
                        ("_primary_term", "primaryTerm"),
                    ] {
                        if let Some(v) = hit.get_mut(key) {
                            fields.insert(dest.to_owned(), v.take());
                        }
                    }
                    if !hit["_source"].is_object() {
                        fields.insert("sourceUnavailable".into(), true.into());
                    }
                    highlights.push(fields);
                }
            }
            for key in ["aggregations", "suggest", "profile"] {
                if let Some(v) = raw.get_mut(key) {
                    extras.insert(key.to_owned(), v.take());
                }
            }
            let metadata_off = body["stored_fields"] == "_none_"
                || body["stored_fields"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|x| x == "_none_"));
            elastic_hits(&raw, metadata_off)
        }
        .map_err(fail)?;
        if large_integer {
            extras.insert("integerText".into(), true.into());
        }
        let mut response = to_json(result.into_message(request).map_err(public)?);
        let payload = &mut response["payload"];
        if let Some(hits) = payload["hits"].as_array_mut() {
            for (hit, extra) in hits.iter_mut().zip(highlights) {
                hit.as_object_mut().unwrap().extend(extra);
            }
        }
        payload.as_object_mut().unwrap().extend(extras);
        Ok(response)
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
    fn malformed_count_or_completion_evidence_is_not_a_clean_zero() {
        let mut body = json!({"took":1,"hits":{"total":0,"hits":[]}});
        for key in ["timed_out", "terminated_early"] {
            body[key] = "false".into();
            assert!(matches!(elastic_result(&body), Err(Code::ParseError)));
            body.as_object_mut().unwrap().remove(key);
        }
        body["_shards"] = json!({"failed":-1});
        assert!(matches!(elastic_result(&body), Err(Code::ParseError)));
        let mut body = json!({"response":{"numFound":0, "docs":[]}, "responseHeader":{"partialResults":"omitted"}});
        assert_eq!(solr_count(&body).unwrap(), SolrCount::Incomplete);
        assert_eq!(
            solr_result(&body, None).unwrap().total_relation,
            TotalRelation::Gte
        );
        body["responseHeader"]["partialResults"] = "unknown".into();
        assert!(matches!(solr_result(&body, None), Err(Code::ParseError)));
        body["responseHeader"]["partialResults"] = false.into();
        body["response"]["numFoundExact"] = "false".into();
        assert!(matches!(solr_result(&body, None), Err(Code::ParseError)));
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
