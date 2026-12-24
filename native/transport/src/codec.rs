//! Validate host input before normalization. In particular, don't let a JSON
//! parser silently replace duplicate keys or round a numeric filter operand.
use std::fmt;

use searchdbpad_core::{request::MAX_SAFE_INTEGER, wire, CoreError, ErrorCode, Operation};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{json, Value};

pub(crate) const MAX_INPUT: usize = 256 * 1024 + 8192;

pub(crate) fn error(code: ErrorCode, op: Operation) -> Value {
    public(CoreError::new(code, op))
}

pub(crate) fn public(err: CoreError) -> Value {
    to_json(wire::error(err))
}

pub(crate) fn envelope(kind: &str, payload: Value) -> Value {
    json!({"version": wire::VERSION, "kind": kind, "payload": payload})
}

pub(crate) fn to_json(value: wire::Value) -> Value {
    use wire::Value as W;
    match value {
        W::Null => Value::Null,
        W::Bool(b) => b.into(),
        W::Number(n) if n.fract() == 0. => (n as i64).into(),
        W::Number(n) => n.into(),
        W::String(s) => s.into(),
        W::Object(fields) => {
            Value::Object(fields.into_iter().map(|(k, v)| (k, to_json(v))).collect())
        }
        W::Array(items) => Value::Array(items.into_iter().map(to_json).collect()),
    }
}

// Called on server documents too. Don't silently coerce long numeric IDs.
pub(crate) fn from_json(value: &Value) -> Result<wire::Value, ErrorCode> {
    use wire::Value as W;
    Ok(match value {
        Value::Null => W::Null,
        Value::Bool(b) => W::Bool(*b),
        Value::Number(n) => {
            let n = n.as_f64().ok_or(ErrorCode::ParseError)?;
            if n.fract() == 0. && n.abs() > MAX_SAFE_INTEGER as f64 {
                return Err(ErrorCode::ParseError);
            }
            W::Number(n)
        }
        Value::String(s) => W::String(s.clone()),
        Value::Object(fields) => W::Object(
            fields
                .iter()
                .map(|(k, v)| Ok((k.clone(), from_json(v)?)))
                .collect::<Result<_, _>>()?,
        ),
        Value::Array(items) => W::Array(items.iter().map(from_json).collect::<Result<_, _>>()?),
    })
}

// Match the Electron editor's decimal comparison without expanding exponents.
fn decimal_key(s: &str) -> Option<(String, i64)> {
    let mut parts = s.trim_start_matches('-').split(['e', 'E']);
    let mantissa = parts.next()?;
    let exponent = parts.next().unwrap_or("0").parse::<i32>().ok()?;
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return Some((String::new(), 0));
    }
    let significant = digits.trim_end_matches('0');
    Some((
        significant.to_owned(),
        i64::from(exponent) - fraction.len() as i64 + (digits.len() - significant.len()) as i64,
    ))
}

fn validate_tokens(input: &str) -> Option<()> {
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut depth = 0u8;
    while let Some(b) = bytes.get(i) {
        match *b {
            b'"' => {
                i += 1;
                while *bytes.get(i)? != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'[' | b'{' => {
                depth += 1;
                if depth > 64 {
                    return None;
                }
            }
            b']' | b'}' => depth = depth.checked_sub(1)?,
            b'-' | b'0'..=b'9' => {
                let start = i;
                while matches!(
                    bytes.get(i),
                    Some(b'-' | b'+' | b'0'..=b'9' | b'.' | b'e' | b'E')
                ) {
                    i += 1;
                }
                let token = &input[start..i];
                let n = token.parse::<f64>().ok()?;
                if !n.is_finite()
                    || (n.fract() == 0. && n.abs() > MAX_SAFE_INTEGER as f64)
                    || decimal_key(token)? != decimal_key(&n.to_string())?
                {
                    return None;
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    Some(())
}

struct Checked(Value);
impl<'de> Deserialize<'de> for Checked {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(CheckedVisitor)
    }
}
struct CheckedVisitor;
impl<'de> Visitor<'de> for CheckedVisitor {
    type Value = Checked;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON")
    }
    fn visit_unit<E>(self) -> Result<Checked, E> {
        Ok(Checked(Value::Null))
    }
    fn visit_bool<E>(self, x: bool) -> Result<Checked, E> {
        Ok(Checked(x.into()))
    }
    fn visit_i64<E>(self, x: i64) -> Result<Checked, E> {
        Ok(Checked(x.into()))
    }
    fn visit_u64<E>(self, x: u64) -> Result<Checked, E> {
        Ok(Checked(x.into()))
    }
    fn visit_f64<E>(self, x: f64) -> Result<Checked, E> {
        Ok(Checked(x.into()))
    }
    fn visit_str<E>(self, x: &str) -> Result<Checked, E> {
        Ok(Checked(x.into()))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Checked, A::Error> {
        let mut out = vec![];
        while let Some(Checked(v)) = seq.next_element()? {
            out.push(v);
        }
        Ok(Checked(Value::Array(out)))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Checked, A::Error> {
        let mut out = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if out.contains_key(&key) {
                return Err(de::Error::custom("duplicate key"));
            }
            let Checked(v) = map.next_value()?;
            out.insert(key, v);
        }
        Ok(Checked(Value::Object(out)))
    }
}

pub fn parse(input: &str) -> Result<Value, Value> {
    parse_limit(input, MAX_INPUT)
}
#[cfg(feature = "desktop")]
pub fn parse_document(input: &str) -> Result<Value, Value> {
    parse_limit(input, 2 * 1024 * 1024)
}
fn parse_limit(input: &str, limit: usize) -> Result<Value, Value> {
    let invalid = || error(ErrorCode::InvalidRequest, Operation::Decode);
    if input.len() > limit {
        return Err(error(ErrorCode::PayloadTooLarge, Operation::Decode));
    }
    validate_tokens(input).ok_or_else(invalid)?;
    serde_json::from_str::<Checked>(input)
        .map(|x| x.0)
        .map_err(|_| invalid())
}

pub(crate) fn decode(input: &str) -> Result<wire::ClientRequest, Value> {
    let value = from_json(&parse(input)?)
        .map_err(|_| error(ErrorCode::InvalidRequest, Operation::Decode))?;
    wire::decode(value).map_err(public)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_duplicate_or_lossy_input() {
        for bad in [
            r#"{"x":{"b":1,"\u0062":2}}"#,
            "1e999",
            "1e-999",
            "1.0000000000000001",
            "9007199254740993",
            "-9007199254740992",
            "9.007199254740993e15",
            "-1e",
            "}",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        for good in [
            r#"{"x":"\"9007199254740993"}"#,
            "1.0",
            "1.100e1",
            "0.00120",
            "0.0",
            "-2e-7",
            "-9007199254740991",
        ] {
            assert!(parse(good).is_ok(), "{good}");
        }
        assert!(parse(&"[".repeat(65)).is_err());
        assert!(parse(&" ".repeat(MAX_INPUT + 1)).is_err());
    }
}
