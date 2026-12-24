//! Typed placeholders occupy complete JSON values. Field names, URL paths
//! and individual substrings cannot be substituted. The rendered request must
//! pass the same validation and byte limits as the ordinary editor.
use super::{Failure, Result, Value, body, json, parse_input, pretty};
use searchdbpad_transport::desktop::validate_query;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Text,
    Integer,
    Number,
    Boolean,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "文本",
            Self::Integer => "整数",
            Self::Number => "数值",
            Self::Boolean => "布尔值",
        }
    }
    fn accepts(self, value: &Value) -> bool {
        match self {
            Self::Text => value
                .as_str()
                .is_some_and(|s| !s.chars().any(char::is_control) && s.len() <= 16384),
            Self::Integer => value.is_i64() || value.is_u64(),
            Self::Number => value.is_number(),
            Self::Boolean => value.is_boolean(),
        }
    }
    fn parse(self, raw: &str) -> Result<Value> {
        if raw.is_empty() || raw.len() > 16384 {
            return Err(Failure::Invalid);
        }
        let val = if self == Self::Text {
            Value::from(raw)
        } else {
            parse_input(raw.trim()).map_err(|_| Failure::Invalid)?
        };
        if !self.accepts(&val) {
            return Err(Failure::Invalid);
        }
        Ok(val)
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub kind: Kind,
    pub initial: String,
}
impl Parameter {
    pub fn valid(&self, value: &str) -> bool {
        self.kind.parse(value).is_ok()
    }
    fn read(v: &Value) -> Result<Self> {
        let name = v["$param"].as_str().ok_or(Failure::Invalid)?;
        if name.is_empty()
            || name.chars().count() > 40
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
            || !v
                .as_object()
                .ok_or(Failure::Invalid)?
                .keys()
                .all(|k| matches!(k.as_str(), "$param" | "type" | "default"))
        {
            return Err(Failure::Invalid);
        }
        let kind = match v["type"].as_str() {
            Some("text") => Kind::Text,
            Some("integer") => Kind::Integer,
            Some("number") => Kind::Number,
            Some("boolean") => Kind::Boolean,
            _ => return Err(Failure::Invalid),
        };
        let initial = match v.get("default") {
            Some(x) if kind.accepts(x) => x
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| x.to_string()),
            Some(_) => return Err(Failure::Invalid),
            None => String::new(),
        };
        Ok(Self {
            name: name.into(),
            kind,
            initial,
        })
    }
}

pub struct Template {
    raw: Value,
    fields: BTreeMap<String, Parameter>,
}
fn visit(v: &Value, fields: &mut BTreeMap<String, Parameter>) -> Result<()> {
    match v {
        Value::Object(map) if map.contains_key("$param") => {
            let p = Parameter::read(v)?;
            if let Some(existing) = fields.get(&p.name) {
                if existing != &p {
                    return Err(Failure::Duplicate);
                }
            } else {
                if fields.len() >= 16 {
                    return Err(Failure::Capacity);
                }
                fields.insert(p.name.clone(), p);
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                visit(v, fields)?;
            }
        }
        Value::Array(items) => {
            for v in items {
                visit(v, fields)?;
            }
        }
        _ => {}
    }
    Ok(())
}
fn substitute(value: &mut Value, values: &BTreeMap<&str, Value>, budget: &mut usize) -> Result<()> {
    match value {
        Value::Object(m) if m.contains_key("$param") => {
            let rendered = values
                .get(m["$param"].as_str().ok_or(Failure::Invalid)?)
                .ok_or(Failure::Missing)?;
            *budget = budget
                .checked_sub(rendered.to_string().len())
                .ok_or(Failure::Capacity)?;
            *value = rendered.clone();
        }
        Value::Object(m) => {
            for v in m.values_mut() {
                substitute(v, values, budget)?;
            }
        }
        Value::Array(items) => {
            for v in items {
                substitute(v, values, budget)?;
            }
        }
        _ => {}
    }
    Ok(())
}

impl Template {
    pub fn read(input: &str) -> Result<Option<Self>> {
        let raw = body(input)?;
        if raw.get("$param").is_some() {
            return Err(Failure::Invalid);
        }
        let mut fields = BTreeMap::new();
        visit(&raw, &mut fields)?;
        Ok((!fields.is_empty()).then_some(Self { raw, fields }))
    }
    pub fn fields(&self) -> impl Iterator<Item = &Parameter> {
        self.fields.values()
    }
    pub fn render(&self, args: &[String], solr: bool) -> Result<String> {
        if args.len() != self.fields.len() {
            return Err(Failure::Missing);
        }
        let mut values = BTreeMap::new();
        for (field, raw) in self.fields().zip(args) {
            values.insert(field.name.as_str(), field.kind.parse(raw)?);
        }
        let mut out = self.raw.clone();
        let mut budget = 256 * 1024;
        substitute(&mut out, &values, &mut budget)?;
        validate_query(&out, solr).map_err(|_| Failure::Invalid)?;
        let text = pretty(&out);
        body(&text)?;
        Ok(text)
    }
}
pub fn example(solr: bool) -> String {
    let limit = json!({"$param":"每页条数","type":"integer","default":20});
    if solr {
        pretty(&json!({"q":{"$param":"查询","type":"text","default":"*:*"},"rows":limit}))
    } else {
        pretty(&json!({"query":{"match_all":{}},"size":limit}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_parameters_are_typed_values_instead_of_text_replacements() {
        let t = Template::read(
            r#"{"query":{"bool":{"filter":[
          {"term":{"city":{"$param":"a","type":"text"}}},
          {"term":{"office":{"$param":"a","type":"text"}}},
          {"range":{"amount":{"lt":{"$param":"b","type":"number","default":0.25}}}}
        ]}},"explain":{"$param":"c","type":"boolean"},"size":{"$param":"d","type":"integer"}}"#,
        )
        .unwrap()
        .unwrap();
        assert_eq!(t.fields().count(), 4);
        let text = r#"quoted"},"script":{"source":"abc"}"#;
        let mut values: Vec<String> = [text, "0.12", "false", "5"].map(String::from).to_vec();
        let v = body(&t.render(&values, false).unwrap()).unwrap();
        assert_eq!(v["query"]["bool"]["filter"][0]["term"]["city"], text);
        assert_eq!(v["query"]["bool"]["filter"][1]["term"]["office"], text);
        assert_eq!(v["size"], 5);
        assert_eq!(v["explain"], false);
        assert_eq!(
            v["query"]["bool"]["filter"][2]["range"]["amount"]["lt"],
            0.12
        );
        assert_eq!(t.render(&values[..3], false), Err(Failure::Missing));
        for (n, bad) in [
            (1, "0.1234567890123456789"),
            (1, "9007199254740992"),
            (2, "yes"),
            (3, "5.5"),
            (3, "10001"),
            (3, "null"),
            (3, "-1"),
            (0, ""),
        ] {
            let old = std::mem::replace(&mut values[n], bad.into());
            assert!(t.render(&values, false).is_err());
            values[n] = old;
        }
    }
    #[test]
    fn malformed_and_ambiguous_templates_do_not_expand() {
        assert!(
            Template::read(r#"{"query":{"match_all":{}}}"#)
                .unwrap()
                .is_none()
        );
        for s in [
            r#"{"$param":"abc","type":"integer"}"#,
            r#"{"size":{"$param":"n","type":"integer","default":"1"}}"#,
            r#"{"size":{"$param":"n","type":"integer","extra":2}}"#,
            r#"{"size":{"$param":"n","type":"integer"},"from":{"$param":"n","type":"text"}}"#,
            r#"{"size":{"$param":"n","type":"array"}}"#,
            r#"{"size":{"$param":"n","type":"integer","default":9007199254740993}}"#,
        ] {
            assert!(Template::read(s).is_err());
        }
        let t = Template::read(r#"{"q":{"$param":"q","type":"text"}}"#)
            .unwrap()
            .unwrap();
        assert!(t.render(&["{!join from=x to=y}".into()], true).is_err());
        assert!(t.render(&["*:*".into()], false).is_err());
        for is_solr in [true, false] {
            let t = Template::read(&example(is_solr)).unwrap().unwrap();
            let args = t.fields().map(|f| f.initial.clone()).collect::<Vec<_>>();
            assert!(t.render(&args, is_solr).is_ok());
        }
        assert!(super::super::simple("amount", "gt", "0.1234567890123456789").is_err());
        assert!(super::super::simple("serial", "term", "001").is_ok());
    }
}
