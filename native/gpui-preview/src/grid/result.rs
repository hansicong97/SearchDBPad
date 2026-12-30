//! Only successful, identity-checked desktop responses reach this classifier.
//! Returned rows, count accuracy and completeness are independent.
use super::{Grid, Value, hits};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Content {
    Rows,
    Extras,
    Count,
    Partial,
    Outside,
    Empty,
    Unknown,
}

fn aggregation(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.iter().any(|(key, v)| match key.as_str() {
            "buckets" => v.is_array() || v.is_object(),
            "meta" | "value_as_string" => false,
            "values" => v.is_array() || v.is_object(),
            "value" => {
                v.is_number()
                    || v.is_boolean()
                    || v.is_string()
                    || v.as_object().is_some_and(|obj| !obj.is_empty())
                    || v.as_array().is_some_and(|items| !items.is_empty())
            }
            "doc_count" | "count" | "min" | "max" | "avg" | "sum" | "sum_of_squares"
            | "variance" | "std_deviation" => v.is_number(),
            _ => aggregation(v),
        })
    })
}

pub(crate) fn count_text(relation: &str, count: Option<u64>) -> String {
    match (relation, count) {
        ("untracked", _) => "未统计总数".into(),
        ("eq", Some(n)) => format!("共匹配 {n} 条"),
        ("gte", Some(n)) if n > 0 => format!("至少匹配 {n} 条"),
        _ => "总数不确定".into(),
    }
}

impl Grid {
    pub(crate) fn incomplete(&self) -> bool {
        self.facts.partial_results || self.facts.terminated_early
    }

    pub(crate) fn row_count(&self) -> usize {
        hits(&self.payload).len()
    }

    pub(super) fn exact_total(&self) -> Option<u64> {
        if self.incomplete() || self.facts.untracked || self.payload["totalRelation"] != "eq" {
            return None;
        }
        self.payload["total"].as_u64()
    }

    pub(crate) fn count_label(&self) -> String {
        let relation = if self.facts.untracked {
            "untracked"
        } else if self.incomplete() {
            "partial"
        } else {
            self.payload["totalRelation"].as_str().unwrap_or_default()
        };
        count_text(relation, self.payload["total"].as_u64())
    }

    pub(super) fn extras(&self) -> String {
        let mut types = vec![];
        if self.payload["aggregations"]
            .as_object()
            .is_some_and(|map| map.values().any(aggregation))
        {
            types.push("统计");
        }
        if self.payload["suggest"]
            .as_object()
            .is_some_and(|map| map.values().any(Value::is_array))
        {
            types.push("搜索建议");
        }
        if self.payload["profile"]["shards"].is_array() {
            types.push("执行分析");
        }
        types.join("、")
    }

    pub(super) fn content(&self) -> Content {
        if self.row_count() != 0 {
            Content::Rows
        } else if !self.extras().is_empty() {
            Content::Extras
        } else if self.page.size == 0 {
            Content::Count
        } else if self.incomplete() {
            Content::Partial
        } else if self.page.overflow {
            Content::Outside
        } else if self.page.ordinary && self.page.offset == 0 && self.exact_total() == Some(0) {
            Content::Empty
        } else {
            Content::Unknown
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Content::*, Grid};
    use serde_json::json;

    #[test]
    fn only_a_complete_ordinary_first_page_with_exact_zero_is_empty() {
        let mut g = Grid::default();
        g.set(json!({"totalRelation":"eq","total":0,"hits":[]}));
        g.set_paging("{}");
        assert_eq!((g.content(), g.page.size), (Empty, 10));
        assert_eq!(g.count_label(), "共匹配 0 条");
        for input in [
            r#"{"search_after":[1]}"#,
            r#"{"collapse":{"field":"name"}}"#,
        ] {
            g.set_paging(input);
            assert_eq!(g.content(), Unknown);
            assert!(!g.page.previous && !g.page.next && !g.page.ordinary);
        }
        g.set_paging(r#"{"from":10}"#);
        assert_eq!(g.content(), Outside);
        assert!(g.page.previous && !g.page.next);
        g.payload["total"] = 10.into();
        g.set_paging(r#"{"from":10}"#);
        assert_eq!(g.content(), Outside);
        g.set_paging("{}");
        assert_eq!(g.content(), Unknown);
        g.payload["totalRelation"] = "gte".into();
        g.set_paging(r#"{"from":10}"#);
        assert_eq!(g.content(), Unknown);
        assert_eq!(g.count_label(), "至少匹配 10 条");
        g.payload["total"] = 0.into();
        assert_eq!(g.count_label(), "总数不确定");
        g.facts.untracked = true;
        g.set_paging(r#"{"size":0,"from":500}"#);
        assert_eq!(g.content(), Count);
        assert_eq!(g.count_label(), "未统计总数");
        assert!(!g.page.previous && !g.page.next && !g.page.overflow);
    }

    #[test]
    fn extras_precede_count_and_overflow_but_not_actual_rows() {
        let mut g = Grid::default();
        g.set(json!({"hits":[],"total":2,"totalRelation":"eq"}));
        for empty in [
            json!(null),
            json!({}),
            json!({"a":{}}),
            json!({"a":{"value":null}}),
            json!({"a":{"value":{}}}),
            json!({"a":{"meta":{"value":1},"unrecognized":false}}),
            json!({"a":{"description":"unknown"}}),
        ] {
            g.payload["aggregations"] = empty;
            g.set_paging(r#"{"size":0}"#);
            assert_eq!(g.content(), Count);
        }
        for stats in [
            json!({"value":0}),
            json!({"doc_count":0}),
            json!({"buckets":[]}),
            json!({"buckets":{}}),
            json!({"nested":{"value":0}}),
        ] {
            g.payload["aggregations"] = json!({"total":stats});
            assert_eq!(g.content(), Extras);
            assert_eq!(g.extras(), "统计");
        }
        g.payload["suggest"] = json!({"word":[]});
        g.payload["profile"] = json!({"shards":[]});
        g.set_paging(r#"{"from":10}"#);
        assert_eq!(g.content(), Extras);
        assert!(g.page.overflow);
        assert_eq!(g.extras(), "统计、搜索建议、执行分析");
        g.payload["hits"] = json!([{}]);
        g.set_paging("{}");
        assert_eq!(g.content(), Rows);
    }

    #[test]
    fn lower_bound_can_page_but_partial_responses_cannot() {
        let mut g = Grid {
            solr: true,
            ..Default::default()
        };
        g.set(json!({"hits":[{},{}],"total":2,"totalRelation":"gte"}));
        g.set_paging("{}");
        assert_eq!(g.page.size, 20);
        assert!(!g.page.next);
        g.set_paging(r#"{"rows":2,"start":2}"#);
        assert!(g.page.previous && g.page.next);
        g.set_paging(r#"{"rows":2,"start":2147483646}"#);
        assert!(!g.page.next);
        g.facts.partial_results = true;
        g.set_paging(r#"{"rows":2,"start":2}"#);
        assert_eq!(g.content(), Rows);
        assert!(g.incomplete() && !g.page.previous && !g.page.next);
        g.payload["hits"] = json!([]);
        g.set_paging(r#"{"start":20}"#);
        assert_eq!(g.content(), Partial);
        assert_eq!(g.count_label(), "总数不确定");
        g.facts.untracked = true;
        g.facts.terminated_early = true;
        assert_eq!(g.count_label(), "未统计总数");
        g.set_paging(r#"{"rows":0}"#);
        assert_eq!(g.content(), Count);
        assert!(g.incomplete());
    }
}
