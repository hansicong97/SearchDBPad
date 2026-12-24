//! The original successful response lives only in its owning tab. Resolve
//! row offsets once, on the first expansion, without reparsing numbers into
//! floats or retaining a second object tree.
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{cell::OnceCell, ops::Range};

#[derive(Deserialize)]
struct Rows<'a> {
    #[serde(borrow, alias = "docs")]
    hits: Vec<&'a RawValue>,
}
#[derive(Deserialize)]
struct Body<'a> {
    #[serde(borrow)]
    hits: Option<Rows<'a>>,
    #[serde(borrow)]
    response: Option<Rows<'a>>,
}

pub struct Original {
    text: String,
    solr: bool,
    rows: OnceCell<Vec<Range<usize>>>,
}

impl Original {
    pub fn new(text: String, solr: bool) -> Self {
        Self {
            text,
            solr,
            rows: OnceCell::new(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn record(&self, index: usize) -> Option<&str> {
        let rows = self.rows.get_or_init(|| self.index().unwrap_or_default());
        self.text.get(rows.get(index)?.clone())
    }

    fn index(&self) -> Option<Vec<Range<usize>>> {
        let response: Body<'_> = serde_json::from_str(&self.text).ok()?;
        let rows = if self.solr {
            response.response
        } else {
            response.hits
        }?;
        rows.hits
            .into_iter()
            .map(|value| {
                let input = value.get();
                // Both slices borrow the same UTF-8 buffer. Use checked offsets
                // and checked slicing so malformed input cannot break a later row.
                let start = (input.as_ptr() as usize).checked_sub(self.text.as_ptr() as usize)?;
                Some(start..start.checked_add(input.len())?)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_keep_server_keys_escapes_and_large_numbers() {
        let hit = r#"{"_id":"008","_index":"北京","_score":4.2000e+03,"_source":{"k":"\u4eac"}}"#;
        let es = Original::new(
            format!(r#"{{"_shards":{{}},"hits":{{"hits":[{{}},{hit},{hit}]}}}}"#),
            false,
        );
        assert!(es.rows.get().is_none());
        assert_eq!(es.record(0), Some("{}"));
        assert_eq!(es.record(1), Some(hit));
        assert_eq!(es.record(2), Some(hit));
        assert_eq!(es.record(3), None);
        assert!(es.text().contains("_shards"));
        let doc = r#"{"sku":"000001","_version_":18446744073709551550}"#;
        let solr = Original::new(
            format!(r#"{{"response":{{"numFound":1,"docs":[{doc}]}}}}"#),
            true,
        );
        assert_eq!(solr.record(0), Some(doc));
        assert!(Original::new(es.text.clone(), true).record(0).is_none());
        assert!(Original::new("{".into(), false).record(0).is_none());
    }
}
