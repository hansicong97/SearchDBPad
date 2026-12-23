use crate::codec::{envelope, error};
use crate::{Reply, Server};
use searchdbpad_core::{ErrorCode as Code, Operation as Op};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn malformed() -> Value {
    error(Code::ParseError, Op::Capabilities)
}

type Fields = BTreeMap<String, String>;

fn walk(properties: &Value, prefix: &str, out: &mut Fields) -> Result<(), Value> {
    for (name, definition) in properties.as_object().ok_or_else(malformed)? {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        if path.len() > 2048 || out.len() >= 20_000 {
            return Err(error(Code::PayloadTooLarge, Op::Capabilities));
        }
        let definition = definition.as_object().ok_or_else(malformed)?;
        let kind = definition
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("object");
        out.insert(path.clone(), kind.into());
        for key in ["properties", "fields"] {
            if let Some(nested) = definition.get(key) {
                walk(nested, &path, out)?;
            }
        }
    }
    Ok(())
}

fn mapping(body: &Value, name: &str) -> Result<Fields, Value> {
    let mut out = Fields::new();
    let mappings = body[name]["mappings"].as_object().ok_or_else(malformed)?;
    if let Some(properties) = mappings.get("properties") {
        walk(properties, "", &mut out)?;
    } else {
        // ES 6 wraps properties inside the mapping type.
        for def in mappings.values() {
            if let Some(props) = def.get("properties") {
                walk(props, "", &mut out)?;
            }
        }
    }
    Ok(out)
}

impl Server {
    pub(crate) async fn resources(&self) -> Result<Vec<String>, Value> {
        let route = match self.kind {
            "core" => "/admin/cores?action=STATUS&indexInfo=false&wt=json",
            "collection" => "/admin/collections?action=LIST&wt=json",
            _ => "/_cat/indices?format=json&h=index",
        };
        let raw = self.send(self.get(route), Op::Capabilities).await?;
        let text = |v: &Value| v.as_str().map(String::from).ok_or_else(malformed);
        let mut names: Vec<String> = match self.kind {
            "core" => raw["status"]
                .as_object()
                .ok_or_else(malformed)?
                .iter()
                .map(|(key, core)| core["name"].as_str().unwrap_or(key).into())
                .collect(),
            "collection" => raw["collections"]
                .as_array()
                .ok_or_else(malformed)?
                .iter()
                .map(text)
                .collect::<Result<_, _>>()?,
            _ => raw
                .as_array()
                .ok_or_else(malformed)?
                .iter()
                .map(|row| text(&row["index"]))
                .collect::<Result<_, _>>()?,
        };
        names.sort();
        names.dedup();
        Ok(names)
    }

    pub(crate) async fn schema(&self, name: &str) -> Reply {
        let mut payload = json!({"connectionId":self.metadata.id(),"resourceName":name});
        let fields = if self.solr() {
            self.unique_keys.lock().unwrap().remove(name);
            let raw = self
                .send(
                    self.get(&format!("/{name}/schema?wt=json")),
                    Op::Capabilities,
                )
                .await?;
            let schema = &raw["schema"];
            let mut fields = Fields::new();
            for field in schema["fields"].as_array().ok_or_else(malformed)? {
                let path = field["name"].as_str().ok_or_else(malformed)?;
                fields.insert(
                    path.into(),
                    field["type"].as_str().unwrap_or("unknown").into(),
                );
            }
            if let Some(key) = schema["uniqueKey"].as_str() {
                let mut cache = self.unique_keys.lock().unwrap();
                if cache.len() >= 256 {
                    cache.pop_first();
                }
                cache.insert(name.into(), key.into());
                payload["uniqueKey"] = key.into();
            }
            fields
        } else {
            let raw = self
                .send(self.get(&format!("/{name}/_mapping")), Op::Capabilities)
                .await?;
            mapping(&raw, name)?
        };
        payload["fields"] = Value::Array(
            fields
                .into_iter()
                .map(|(path, kind)| json!({"name":path,"type":kind}))
                .collect(),
        );
        Ok(envelope("schema", payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_and_typeless_paths_agree() {
        let fields = json!({"properties":{"user":{"properties":{"name":{"type":"text","fields":{"raw":{"type":"keyword"}}}}}}});
        let typed = json!({"orders":{"mappings":{"doc":fields}}});
        let typeless = json!({"orders":{"mappings":fields}});
        let paths = mapping(&typed, "orders").unwrap();
        assert_eq!(paths, mapping(&typeless, "orders").unwrap());
        assert_eq!(paths["user.name.raw"], "keyword");
        assert!(mapping(&typeless, "other").is_err());
    }
}
