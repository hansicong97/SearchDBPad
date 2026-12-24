//! Keep a path per column instead of splitting a display label on dots.
//! Source objects are never flattened in the response or on the clipboard.
use super::{AVAILABLE, Value, hits};
use std::{borrow::Cow, collections::BTreeMap};

#[derive(Debug)]
enum Path {
    Index,
    Source(Vec<String>),
    Stored(String),
}

#[derive(Default)]
pub(super) struct Projection(BTreeMap<String, Path>);

fn segment(name: &str) -> Cow<'_, str> {
    if matches!(name, "" | "_id" | "_index" | "主键")
        || name.contains(['.', '\\', '"', '[', ']'])
        || name.chars().any(char::is_control)
    {
        Cow::Owned(serde_json::to_string(name).unwrap())
    } else {
        Cow::Borrowed(name)
    }
}

impl Projection {
    pub(super) fn get<'a>(&self, hit: &'a Value, key: &str) -> Option<&'a Value> {
        match self.0.get(key)? {
            Path::Index => hit.get("index"),
            Path::Stored(name) => hit.get("storedFields")?.get(name),
            Path::Source(keys) => keys.iter().try_fold(hit.get("fields")?, |v, k| v.get(k)),
        }
    }

    fn walk<'a>(&mut self, value: &'a Value, stack: &mut Vec<&'a str>, label: &mut String) {
        if let Some(children) = value
            .as_object()
            .filter(|m| !m.is_empty() && stack.len() < 24)
        {
            let mark = label.len();
            for (key, child) in children {
                if self.0.len() == AVAILABLE {
                    return;
                }
                if key.len() > 1024 {
                    continue;
                }
                if mark != 0 {
                    label.push('.');
                }
                label.push_str(&segment(key));
                if label.len() <= 1024 {
                    stack.push(key);
                    self.walk(child, stack, label);
                    stack.pop();
                }
                label.truncate(mark);
            }
        } else if !stack.is_empty() && !self.0.contains_key(label) {
            let path = stack.iter().map(|p| (*p).to_owned()).collect();
            self.0.insert(label.clone(), Path::Source(path));
        }
    }

    pub(super) fn read(payload: &Value, solr: bool) -> Self {
        let mut out = Self::default();
        let hits = hits(payload);
        if !solr
            && hits
                .iter()
                .any(|v| v["index"].is_string() && v["index"] != payload["resourceName"])
        {
            out.0.insert("_index".into(), Path::Index);
        }
        let (mut stack, mut label) = (Vec::new(), String::new());
        for hit in hits {
            if out.0.len() == AVAILABLE {
                break;
            }
            out.walk(&hit["fields"], &mut stack, &mut label);
            if let Some(stored) = hit["storedFields"].as_object() {
                for name in stored.keys() {
                    if out.0.len() == AVAILABLE {
                        break;
                    }
                    if name.len() <= 1024 {
                        let key = format!("fields[{}]", serde_json::to_string(name).unwrap());
                        if key.len() <= 1024 {
                            out.0
                                .entry(key)
                                .or_insert_with(|| Path::Stored(name.clone()));
                        }
                    }
                }
            }
        }
        out
    }

    pub(super) fn names(&self) -> Vec<String> {
        let mut columns: Vec<_> = self.0.keys().cloned().collect();
        let first = [
            "_index",
            "status",
            "created_at",
            "amount",
            "channel",
            "reason",
        ];
        columns.sort_by_key(|name| first.iter().position(|&k| k == name).unwrap_or(first.len()));
        columns
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn metadata_literal_dotted_and_nested_fields_remain_distinct() {
        let data = json!({"resourceName":"orders-*","hits":[
            {"id":"A", "index":"orders-1","fields":{"_id":0,"_index":"literal","a.b":false,"a":{"b":1},"x":[],"y":{},"":null},
             "storedFields":{"a.b":[3]}},
            {"id":"A", "index":"orders-2","fields":{"a.b":true,"a":null}}
        ]});
        let projection = Projection::read(&data, false);
        let a = &data["hits"][0];
        let b = &data["hits"][1];
        let field = |k| projection.get(a, k).unwrap();
        assert_eq!(field("_index"), "orders-1");
        assert_eq!(field("\"_index\""), "literal");
        assert_eq!(field("\"_id\""), 0);
        assert_eq!(field("a.b"), 1);
        assert_eq!(field("\"a.b\""), false);
        assert_eq!(field("fields[\"a.b\"]"), &json!([3]));
        assert_eq!(field("x"), &json!([]));
        assert_eq!(field("y"), &json!({}));
        assert!(field("\"\"").is_null());
        assert!(projection.get(b, "a.b").is_none());
        assert_eq!(projection.get(b, "_index").unwrap(), "orders-2");
        assert_eq!(projection.names()[0], "_index");
        assert!(Projection::read(&data, true).get(a, "_index").is_none());
    }

    #[test]
    fn object_arrays_stay_intact_and_unusual_names_cannot_collide() {
        let data = json!({"hits":[{"fields":{"a":{"x.y":5},"a.x":{"y":6},"__proto__":{"constructor":42},"tags":[{"name":"one"}]}}]});
        let p = Projection::read(&data, false);
        let get = |key| p.get(&data["hits"][0], key).unwrap();
        assert_eq!(get("a.\"x.y\""), 5);
        assert_eq!(get("\"a.x\".y"), 6);
        assert_eq!(get("__proto__.constructor"), 42);
        assert!(get("tags").is_array());
    }
}
