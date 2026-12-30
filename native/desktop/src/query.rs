//! Pure query transforms. They return editable text, never execute it.
use crate::{Failure, Result};
use searchdbpad_transport::parse_input;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub mod response;
pub mod template;

pub fn stamp() -> String {
    let t = time::OffsetDateTime::now_utc();
    format!(
        "{} {:02}:{:02}:{:02} UTC",
        t.date(),
        t.hour(),
        t.minute(),
        t.second()
    )
}
pub const OPERATORS: [&str; 7] = ["term", "match", "gt", "gte", "lt", "lte", "exists"];

pub fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("JSON")
}
pub fn body(text: &str) -> Result<Value> {
    if text.len() > 256 * 1024 {
        return Err(Failure::Capacity);
    }
    parse_input(text)
        .ok()
        .filter(Value::is_object)
        .ok_or(Failure::Invalid)
}

// Match the workbench's single-condition coercion. Preserve leading zeros,
// exact long identifiers and decimals that the wire model cannot represent.
// A quoted JSON string explicitly requests text, including leading spaces.
fn simple_scalar(raw: &str) -> Value {
    let text = raw.trim();
    let natural = text.strip_prefix('-').unwrap_or(text);
    let numeric = !natural.is_empty() && natural.bytes().all(|c| c.is_ascii_digit() || c == b'.');
    if (numeric || matches!(text, "true" | "false" | "null") || text.starts_with('"'))
        && let Ok(v) = parse_input(text)
        && !v.is_array()
        && !v.is_object()
    {
        return v;
    }
    text.into()
}

#[derive(Debug, PartialEq, Eq)]
pub struct SimpleFilter {
    pub field: String,
    pub operator: usize,
    pub value: String,
}
/// Only map exact simple clauses back to controls. In particular, never
/// present the first clause of a compound filter as the complete condition.
pub fn simple_filter(body: &Value) -> Option<SimpleFilter> {
    fn pair(v: &Value) -> Option<(&str, &Value)> {
        let o = v.as_object()?;
        if o.len() != 1 {
            return None;
        }
        o.iter().next().map(|(k, v)| (k.as_str(), v))
    }
    let (kind, clause) = pair(&body["query"])?;
    let (field, value) = pair(clause)?;
    let (field, op, raw) = match kind {
        "exists" if field == "field" => (value.as_str()?, kind, String::new()),
        "match" => (field, kind, value.as_str()?.to_owned()),
        "term" | "range" => {
            let (op, v) = if kind == "range" {
                pair(value)?
            } else {
                (kind, value)
            };
            if v.is_array() || v.is_object() {
                return None;
            }
            let raw = match v {
                Value::String(s)
                    if !s.is_empty()
                        && simple_scalar(s) == *v
                        && (op == "term" || s.parse::<f64>().is_err()) =>
                {
                    s.clone()
                }
                _ => v.to_string(),
            };
            (field, op, raw)
        }
        _ => return None,
    };
    if raw.chars().any(char::is_control) {
        return None;
    }
    let operator = OPERATORS.iter().position(|k| *k == op)?;
    let candidate = simple(field, op, &raw).ok()?;
    if self::body(&candidate).ok()?["query"] != body["query"] {
        return None;
    }
    Some(SimpleFilter {
        field: field.into(),
        operator,
        value: raw,
    })
}

pub fn simple(field: &str, operator: &str, raw: &str) -> Result<String> {
    let field = field.trim();
    if field.is_empty()
        || field.len() > 1024
        || field.chars().any(char::is_control)
        || raw.len() > 65536
    {
        return Err(Failure::Invalid);
    }
    if operator != "exists" && raw.trim().is_empty() {
        return Err(Failure::Invalid);
    }
    // Numeric ranges must never silently change to lexical comparisons.
    // The user can still explicitly request a quoted text operand.
    if matches!(operator, "gt" | "gte" | "lt" | "lte")
        && raw.trim().parse::<f64>().is_ok()
        && serde_json::from_str::<&serde_json::value::RawValue>(raw).is_ok()
        && parse_input(raw).is_err()
    {
        return Err(Failure::Precision);
    }
    let scalar = if operator == "match" || operator == "exists" {
        Value::from(raw)
    } else {
        simple_scalar(raw)
    };
    let query = match operator {
        "term" => json!({"term":{(field):scalar}}),
        "match" => json!({"match":{(field):raw}}),
        "gt" | "gte" | "lt" | "lte" => json!({"range":{(field):{(operator):scalar}}}),
        "exists" => json!({"exists":{"field":field}}),
        _ => return Err(Failure::Invalid),
    };
    let text = pretty(&json!({"query":query,"size":20}));
    body(&text)?;
    Ok(text)
}
pub fn solr(q: &str, filters: &str, sort: &str, start: &str, rows: &str) -> Result<String> {
    let int = |s: &str| s.trim().parse::<u32>().map_err(|_| Failure::Invalid);
    let rows = int(rows)?;
    let fq = filters
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if rows > 10000
        || fq.len() > 100
        || q.trim().is_empty()
        || [q, filters, sort]
            .iter()
            .any(|s| s.contains("{!") || s.len() > 65536)
    {
        return Err(Failure::Invalid);
    }
    let mut v = json!({"q":q,"fq":fq,"start":int(start)?,"rows":rows});
    if !sort.trim().is_empty() {
        v["sort"] = sort.trim().into();
    }
    Ok(pretty(&v))
}

pub fn page(text: &str, solr: bool, delta: i8, limit: Option<u64>) -> Result<String> {
    let mut q = body(text)?;
    if q.get("search_after").is_some() {
        return Err(Failure::Unsupported);
    }
    let (offset, size) = if solr {
        ("start", "rows")
    } else {
        ("from", "size")
    };
    let n = limit.unwrap_or_else(|| q[size].as_u64().unwrap_or(if solr { 20 } else { 10 }));
    if !(1..=10000).contains(&n) {
        return Err(Failure::Invalid);
    }
    let start = if limit.is_some() {
        0
    } else {
        q[offset].as_u64().unwrap_or(0)
    };
    let next = match delta {
        1 => start.checked_add(n).ok_or(Failure::Capacity)?,
        -1 => start.saturating_sub(n),
        0 => start,
        _ => return Err(Failure::Invalid),
    };
    if next > i32::MAX as u64 {
        return Err(Failure::Capacity);
    }
    q[offset] = next.into();
    q[size] = n.into();
    Ok(pretty(&q))
}

pub fn sort_by(text: &str, solr: bool, field: &str, desc: bool) -> Result<String> {
    if field.is_empty()
        || field
            .chars()
            .any(|c| !(c.is_alphanumeric() || "-_.".contains(c)))
    {
        return Err(Failure::Invalid);
    }
    let mut q = body(text)?;
    let order = if desc { "desc" } else { "asc" };
    q["sort"] = if solr {
        format!("{field} {order}").into()
    } else {
        json!([{(field):order}])
    };
    q[if solr { "start" } else { "from" }] = 0.into();
    q.as_object_mut().unwrap().remove("search_after");
    Ok(pretty(&q))
}

#[derive(Clone)]
pub struct Sample {
    pub at: String,
    pub target: String,
    pub request: String,
    pub count: u64,
    pub relation: String,
    pub took: u64,
    pub rows: usize,
    ranks: Option<BTreeMap<(String, String), usize>>,
}
impl Sample {
    pub fn from_response(target: String, request: String, payload: &Value, solr: bool) -> Self {
        Self::from_response_ids(target, request, payload, solr, |_, row| {
            row["id"].as_str().map(str::to_owned)
        })
    }

    /// A Solr schema can arrive after the response. The desktop caller can
    /// supply the same verified keys it uses for selection without mutating
    /// the response or cloning entire documents.
    pub fn from_response_ids(
        target: String,
        request: String,
        payload: &Value,
        solr: bool,
        mut key: impl FnMut(usize, &Value) -> Option<String>,
    ) -> Self {
        let hits = payload["hits"].as_array().map_or(&[][..], Vec::as_slice);
        let mut ids = BTreeMap::new();
        let valid = hits.iter().take(100).enumerate().all(|(i, row)| {
            let index = if solr {
                target.as_str()
            } else {
                row["index"].as_str().unwrap_or("")
            };
            let Some(id) = key(i, row) else { return false };
            !id.is_empty()
                && !index.is_empty()
                && ids.insert((index.to_owned(), id), i + 1).is_none()
        });
        let t = time::OffsetDateTime::now_utc();
        Self {
            at: format!(
                "{} {:02}:{:02}:{:02} UTC",
                t.date(),
                t.hour(),
                t.minute(),
                t.second()
            ),
            target,
            request,
            count: payload["total"].as_u64().unwrap_or(0),
            relation: payload["totalRelation"].as_str().unwrap_or("eq").into(),
            took: payload["took"].as_u64().unwrap_or(0),
            rows: hits.len().min(100),
            ranks: valid.then_some(ids),
        }
    }
    pub fn compare(&self, b: &Self) -> Result<Value> {
        if self.target != b.target {
            return Err(Failure::Changed);
        }
        let desc = |s: &Self| -> Result<Value> {
            let q = body(&s.request)?;
            let count = (s.relation != "untracked").then_some(s.count);
            Ok(
                json!({"执行时间":s.at,"命中":count,"精度":s.relation,"耗时 ms":s.took,"取本页前":s.rows,"排序":q.get("sort"),"起始":q.get("from").or(q.get("start")).and_then(Value::as_u64).unwrap_or(0)}),
            )
        };
        let x = body(&self.request)?;
        let y = body(&b.request)?;
        let mut changes = vec![];
        for k in x
            .as_object()
            .unwrap()
            .keys()
            .chain(y.as_object().unwrap().keys().filter(|k| x.get(k).is_none()))
        {
            if x.get(k) != y.get(k) {
                changes.push(json!({"字段":k,"A":x.get(k),"B":y.get(k)}));
            }
        }
        let mut value = json!({"范围":"仅比较该次请求本页前 100 条。排序或数据可能变化，移入移出不表示全量增删。","目标":self.target,"A":desc(self)?,"B":desc(b)?,"请求变化":changes});
        if let (Some(a), Some(b)) = (&self.ranks, &b.ranks) {
            let mut moved = vec![];
            for (id, pos) in a {
                if let Some(next) = b.get(id)
                    && next != pos
                {
                    moved.push(json!({"资源":id.0,"ID":id.1,"A":pos,"B":next}));
                }
            }
            value["排名变化"] = moved.into();
            value["移入"] = json!(b.keys().filter(|k| !a.contains_key(k)).collect::<Vec<_>>());
            value["移出"] = json!(a.keys().filter(|k| !b.contains_key(k)).collect::<Vec<_>>());
        } else {
            value["提示"] = "文档标识缺失或重复，无法可靠比较排名".into();
        }
        Ok(value)
    }
}
