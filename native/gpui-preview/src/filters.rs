//! Typed browse requests. An editable form and the last submitted request
//! are distinct. Sorting a header must never submit partially entered filters.
use searchdbpad_desktop::query;
use serde_json::{Value, json};
mod logic;
pub(crate) use logic::{FilterSet, Logic, fq_lines, simple_fq};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CellFilter {
    Replace,
    Exclude,
    Append,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Id,
    Keyword,
    Text,
    Number,
    Boolean,
    Date,
    Unsupported,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Op {
    #[default]
    Equal,
    NotEqual,
    Match,
    Greater,
    AtLeast,
    Less,
    AtMost,
    Between,
    Exists,
}
use Op::*;

impl Kind {
    pub(crate) fn for_field(name: &str, kind: &str) -> Self {
        if name == "_id" {
            return Self::Id;
        }
        match kind {
            "boolean" | "bool" => Self::Boolean,
            "double" | "long" | "integer" | "float" | "short" | "byte" | "unsigned_long"
            | "scaled_float" | "half_float" | "int" | "pint" | "plong" | "pfloat" | "pdouble" => {
                Self::Number
            }
            "date" | "date_nanos" | "pdate" => Self::Date,
            "keyword" | "constant_keyword" | "wildcard" | "string" | "ip" | "version" => {
                Self::Keyword
            }
            "text" | "match_only_text" | "search_as_you_type" => Self::Text,
            k if k.starts_with("text_") => Self::Text,
            "nested" | "object" | "geo_point" | "geo_shape" | "mixed" | "dense_vector"
            | "sparse_vector" | "binary" | "completion" => Self::Unsupported,
            _ => Self::Unknown,
        }
    }

    pub(crate) fn operations(self) -> &'static [Op] {
        match self {
            Self::Id => &[Equal, NotEqual],
            Self::Keyword | Self::Boolean => &[Equal, NotEqual, Exists],
            Self::Number => &[
                Equal, NotEqual, Greater, AtLeast, Less, AtMost, Between, Exists,
            ],
            Self::Date => &[Between, Less, Greater, Exists],
            Self::Text => &[Match, Exists],
            Self::Unsupported => &[Exists],
            Self::Unknown => &[
                Equal, NotEqual, Match, Greater, AtLeast, Less, AtMost, Exists,
            ],
        }
    }
    pub(crate) fn sortable(self, key: &str) -> bool {
        !matches!(self, Self::Id | Self::Text | Self::Unsupported)
            && !key.is_empty()
            && key.len() <= 1024
            && key
                .chars()
                .all(|c| c.is_alphanumeric() || "-_.".contains(c))
    }
}

impl Op {
    pub(crate) fn label(self, kind: Kind) -> &'static str {
        match self {
            Equal => "等于",
            NotEqual => "不等于",
            Match => "全文匹配",
            Less if kind == Kind::Date => "早于",
            Greater if kind == Kind::Date => "晚于",
            Greater => "大于",
            AtLeast => "大于等于",
            Less => "小于",
            AtMost => "小于等于",
            Between => "介于",
            Exists => "存在",
        }
    }
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Equal => "=",
            NotEqual => "≠",
            Match => "匹配",
            Greater => ">",
            AtLeast => "≥",
            Less => "<",
            AtMost => "≤",
            Between => "介于",
            Exists => "存在",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sort {
    pub key: String,
    pub desc: bool,
}
impl Default for Sort {
    fn default() -> Self {
        Self {
            key: String::new(),
            desc: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Clause {
    pub field: String,
    pub op: Op,
    pub low: String,
    pub high: String,
    pub kind: Kind,
}

pub(crate) type Check<T> = Result<T, &'static str>;

pub(crate) fn number(text: &str) -> Check<Value> {
    let text = text.trim().strip_prefix('+').unwrap_or(text.trim());
    searchdbpad_transport::parse_input(text)
        .ok()
        .filter(Value::is_number)
        .ok_or("请填写有效数字，避免超出支持的精度。")
}

pub(crate) fn local_date(text: &str) -> Check<jiff::civil::DateTime> {
    if let Ok(stamp) = text.parse::<jiff::Timestamp>() {
        return Ok(jiff::tz::TimeZone::system().to_datetime(stamp));
    }
    text.trim().parse().map_err(|_| "请填写有效的日期和时间。")
}

pub(crate) fn in_zone(text: &str, zone: &jiff::tz::TimeZone) -> Check<jiff::Timestamp> {
    if let Ok(stamp) = text.parse::<jiff::Timestamp>() {
        return Ok(stamp);
    }
    let local = local_date(text)?;
    zone.to_ambiguous_timestamp(local)
        .unambiguous()
        .map_err(|_| "本地时间不存在或有歧义，请核对时区和时间。")
}

impl Clause {
    pub(crate) fn empty(&self) -> bool {
        self.field.is_empty() && self.low.is_empty() && self.high.is_empty() && self.op == Equal
    }

    fn operand(&self, raw: &str) -> Check<Value> {
        if raw.trim().is_empty() {
            return Err("请填写筛选值。");
        }
        if raw.len() > 65536 {
            return Err("筛选值过长。");
        }
        match self.kind {
            Kind::Number => number(raw),
            Kind::Boolean => raw
                .trim()
                .parse::<bool>()
                .map(Value::Bool)
                .map_err(|_| "请选择 true 或 false。"),
            Kind::Date => Ok(in_zone(raw, &jiff::tz::TimeZone::system())?
                .to_string()
                .into()),
            Kind::Unknown
                if matches!(self.op, Greater | AtLeast | Less | AtMost)
                    && raw.trim().parse::<f64>().is_ok() =>
            {
                number(raw)
            }
            _ => Ok(raw.into()),
        }
    }
    pub(crate) fn values(&self) -> Check<(Value, Value)> {
        let key = &self.field;
        if key.is_empty() {
            return Err("请填写要筛选的字段。");
        }
        if key.len() > 1024 || key.chars().any(char::is_control) {
            return Err("请核对字段名称。");
        }
        if !self.kind.operations().contains(&self.op) {
            return Err("请选择适用于该字段的操作符。");
        }
        if self.op == Exists {
            return Ok((Value::Null, Value::Null));
        }
        let low = self.operand(&self.low)?;
        if self.op != Between {
            return Ok((low, Value::Null));
        }
        let high = self.operand(&self.high)?;
        let reversed = if self.kind == Kind::Number {
            match (low.as_i64(), high.as_i64()) {
                (Some(a), Some(b)) => a > b,
                _ => low.as_f64() > high.as_f64(),
            }
        } else {
            low.as_str().and_then(|v| v.parse::<jiff::Timestamp>().ok())
                > high
                    .as_str()
                    .and_then(|v| v.parse::<jiff::Timestamp>().ok())
        };
        if reversed {
            return Err("起始值不能大于结束值。");
        }
        Ok((low, high))
    }

    fn elastic(&self) -> Check<Value> {
        let field = &self.field;
        let (lo, hi) = self.values()?;
        Ok(match self.op {
            Equal => json!({"term":{(field):lo}}),
            NotEqual => json!({"bool":{"must_not":{"term":{(field):lo}}}}),
            Match => json!({"match":{(field):lo}}),
            Exists => json!({"exists":{"field":field}}),
            Between => json!({"range":{(field):{"gte":lo,"lte":hi}}}),
            op => {
                let name = match op {
                    Greater => "gt",
                    AtLeast => "gte",
                    Less => "lt",
                    AtMost => "lte",
                    _ => unreachable!(),
                };
                json!({"range":{(field):{(name):lo}}})
            }
        })
    }
}

pub(crate) fn ordered(body: &str, solr: bool, sort: &Sort, page: u64) -> Check<String> {
    let mut q = query::body(body).map_err(|_| "请检查查询内容。")?;
    q.as_object_mut().unwrap().remove("sort");
    let raw = query::pretty(&q);
    let raw = if sort.key.is_empty() {
        raw
    } else {
        query::sort_by(&raw, solr, &sort.key, sort.desc).map_err(|_| "请检查排序字段。")?
    };
    query::page(&raw, solr, 0, Some(page)).map_err(|_| "请检查每页条数或筛选内容。")
}

pub(crate) fn build(clauses: &[Clause], solr: bool, sort: &Sort, page: u64) -> Check<String> {
    build_grouped(clauses, solr, sort, page, &Logic::default())
}

pub(crate) fn build_grouped(
    clauses: &[Clause],
    solr: bool,
    sort: &Sort,
    page: u64,
    logic: &Logic,
) -> Check<String> {
    if clauses.len() > 4 {
        return Err("最多可添加 4 个筛选条件。");
    }
    let empty = clauses.is_empty() || clauses.len() == 1 && clauses[0].empty();
    let clauses = if empty { &[][..] } else { clauses };
    let body = if solr {
        // Keep Solr's existing q and fq syntax. Do not reinterpret those fields as Elasticsearch terms.
        let q = clauses.first().map_or("", |c| c.field.as_str());
        let fq = logic.solr(clauses.first().map_or("", |c| c.low.as_str()))?;
        query::solr(
            if q.is_empty() { "*:*" } else { q },
            &fq,
            "",
            "0",
            &page.to_string(),
        )
        .map_err(|_| "请检查 Solr 的 q 和 fq。")?
    } else {
        let mut segments = vec![];
        for group in logic.groups(clauses.len())? {
            let mut items = clauses[group]
                .iter()
                .map(Clause::elastic)
                .collect::<Check<Vec<_>>>()?;
            segments.push(if items.len() == 1 {
                items.pop().unwrap()
            } else {
                json!({"bool":{"must":items}})
            });
        }
        let predicate = match segments.len() {
            0 => json!({"match_all":{}}),
            1 => segments.pop().unwrap(),
            _ => json!({"bool":{"should":segments,"minimum_should_match":1}}),
        };
        query::pretty(&json!({"query":predicate}))
    };
    ordered(&body, solr, sort, page)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn clause(field: &str, kind: Kind, op: Op, low: &str, high: &str) -> Clause {
        Clause {
            field: field.into(),
            kind,
            op,
            low: low.into(),
            high: high.into(),
        }
    }

    #[test]
    fn a_late_mapping_and_ineffective_solr_whitespace_are_not_user_edits() {
        let mut form = FilterSet::default();
        form.clauses
            .push(clause("status", Kind::Unknown, Equal, "failed", ""));
        let mut mapped = form.clone();
        mapped.clauses[0].kind = Kind::Keyword;
        assert!(form.same_input(&mapped, false));
        mapped.clauses[0].low = "FAILED".into();
        assert!(!form.same_input(&mapped, false));
        mapped = form.clone();
        mapped.clauses[0].op = NotEqual;
        assert!(!form.same_input(&mapped, false));
        let mut solr = FilterSet::default();
        solr.clauses
            .push(clause("*:*", Kind::Unknown, Equal, " \n ", ""));
        assert!(solr.same_input(&FilterSet::default(), true));
        solr.clauses[0].low = "status:failed\nchannel:app".into();
        let mut next = solr.clone();
        next.clauses[0].field.clear();
        next.clauses[0].low = "  status:failed \r\n \nchannel:app\n".into();
        assert!(solr.same_input(&next, true));
        next.logic.set(1, 2, true);
        assert!(!solr.same_input(&next, true));
        next.logic = Logic::default();
        next.clauses[0].low = "channel:app\nstatus:failed".into();
        assert!(!solr.same_input(&next, true));
    }

    #[test]
    fn all_fourteen_join_patterns_apply_and_before_or_on_both_protocols() {
        let mut cases = 0;
        for n in 2..=4 {
            let rows: Vec<_> = (0..n)
                .map(|i| clause(&format!("k{i}"), Kind::Keyword, Equal, "yes", ""))
                .collect();
            for bits in 0..(1 << (n - 1)) {
                let mut logic = Logic::default();
                let mut expected = vec![vec!["k0:yes".to_owned()]];
                for i in 1..n {
                    let or = bits & (1 << (i - 1)) != 0;
                    logic.set(i, n, or);
                    if or {
                        expected.push(vec![]);
                    }
                    expected.last_mut().unwrap().push(format!("k{i}:yes"));
                }
                let body = query::body(
                    &build_grouped(&rows, false, &Sort::default(), 20, &logic).unwrap(),
                )
                .unwrap();
                let q = &body["query"];
                let segments = if bits == 0 {
                    vec![q.clone()]
                } else {
                    assert_eq!(q["bool"]["minimum_should_match"], 1);
                    q["bool"]["should"].as_array().unwrap().clone()
                };
                assert_eq!(segments.len(), expected.len());
                let mut index = 0;
                for (segment, group) in segments.iter().zip(&expected) {
                    let items = if group.len() == 1 {
                        vec![segment.clone()]
                    } else {
                        segment["bool"]["must"].as_array().unwrap().clone()
                    };
                    assert_eq!(items.len(), group.len());
                    for item in items {
                        assert_eq!(item, json!({"term":{(format!("k{index}")):"yes"}}));
                        index += 1;
                    }
                }
                let lines = expected.iter().flatten().cloned().collect::<Vec<_>>();
                let solr = clause("status:paid", Kind::Unknown, Equal, &lines.join("\n"), "");
                let body = query::body(
                    &build_grouped(&[solr], true, &Sort::default(), 20, &logic).unwrap(),
                )
                .unwrap();
                assert_eq!(body["q"], "status:paid");
                if bits == 0 {
                    assert_eq!(body["fq"], json!(lines));
                } else {
                    let groups = expected
                        .iter()
                        .map(|g| {
                            if g.len() > 1 {
                                format!("({})", g.join(" AND "))
                            } else {
                                g[0].clone()
                            }
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(body["fq"], json!([groups.join(" OR ")]));
                }
                cases += 1;
            }
        }
        assert_eq!(cases, 14);
    }

    #[test]
    fn relationships_follow_their_own_row_and_never_skip_incomplete_operands() {
        let mut f = FilterSet {
            clauses: vec![
                clause("status", Kind::Keyword, Equal, "failed", ""),
                clause("channel", Kind::Keyword, Equal, "app", ""),
                clause("amount", Kind::Number, Greater, "368", ""),
            ],
            ..Default::default()
        };
        f.logic.set(1, 3, true);
        assert_eq!(
            f.summary(false),
            "status = failed 或 (channel = app 且 amount > 368)"
        );
        let mut blank = f.clauses.clone();
        blank[2].low.clear();
        assert!(build_grouped(&blank, false, &f.order, 20, &f.logic).is_err());
        f.logic.append();
        f.logic.set(3, 4, true);
        let mut middle = f.logic.clone();
        middle.remove(1);
        assert!(!middle.is_or(1) && middle.is_or(2));
        f.logic.remove(0);
        assert_eq!(middle, f.logic);
        f.logic.remove(2);
        assert!(!f.logic.has_or());
        let mut hidden = FilterSet::default();
        hidden
            .clauses
            .push(clause("api_token", Kind::Keyword, Equal, "private", ""));
        assert!(!hidden.summary(false).contains("private"));
    }

    #[test]
    fn solr_native_fq_is_preserved_and_invalid_or_edits_are_blocked() {
        let mut logic = Logic::default();
        let complex = "a:1\nprice:[1 TO 10]";
        assert_eq!(logic.solr(complex).unwrap(), complex);
        logic.set(1, 2, true);
        assert_eq!(
            logic.solr("status:failed\n\nchannel:app").unwrap(),
            "status:failed OR channel:app"
        );
        for bad in [
            complex,
            "a:1",
            "a:1\nb:2\nc:3",
            "a:1\n{!x}b:2",
            "a:1\nb:AND",
            "a:1\n_query_:bad",
            "a:1\nb:*",
            "a:1\nb:x OR c:y",
        ] {
            assert!(logic.solr(bad).is_err());
        }
    }

    #[test]
    fn first_browse_refresh_and_reset_keep_the_configured_page_for_every_engine() {
        for engine in 0..3 {
            let solr = engine == 2;
            for page in [20, 50, 100] {
                let first = crate::FirstPage::new("test".into(), "orders", engine, page).unwrap();
                let reset = build(&[], solr, &Sort::default(), page).unwrap();
                assert_eq!(first.body, reset);
                let expected = if solr {
                    json!({"q":"*:*", "fq":[], "start":0, "rows":page})
                } else {
                    json!({"query":{"match_all":{}}, "from":0, "size":page})
                };
                for seq in [1, 2] {
                    let (body, cancel) =
                        crate::request("test", "orders", seq, solr, &first.body).unwrap();
                    let request = query::body(&body).unwrap();
                    let stop = query::body(&cancel).unwrap();
                    assert_eq!(request["payload"]["query"], expected);
                    for key in ["requestSeq", "connectionId", "resourceName"] {
                        assert_eq!(request["payload"][key], stop["payload"][key]);
                    }
                }
                let next = query::page(&first.body, solr, 1, None).unwrap();
                let next = query::body(&next).unwrap();
                assert_eq!(next[if solr { "start" } else { "from" }], page);
                assert_eq!(next[if solr { "rows" } else { "size" }], page);
            }
        }
    }

    #[test]
    fn empty_first_page_and_failed_orders_use_the_same_page_size() {
        for solr in [false, true] {
            let q = query::body(&build(&[], solr, &Sort::default(), 50).unwrap()).unwrap();
            assert_eq!(q[if solr { "rows" } else { "size" }], 50);
            let one = if solr {
                clause("*:*", Kind::Unknown, Equal, "status:failed", "")
            } else {
                clause("status", Kind::Keyword, Equal, "failed", "")
            };
            let q = query::body(&build(&[one], solr, &Sort::default(), 50).unwrap()).unwrap();
            if solr {
                assert_eq!(q["fq"][0], "status:failed");
            } else {
                assert_eq!(q["query"], json!({"term":{"status":"failed"}}));
            }
        }
    }
    #[test]
    fn exact_string_boolean_and_range_keep_their_wire_types() {
        let rows = [
            clause("status", Kind::Keyword, Equal, "001", ""),
            clause("enabled", Kind::Boolean, NotEqual, "false", ""),
            clause("amount", Kind::Number, Between, "4.5", "24"),
            clause("title", Kind::Text, Match, "下单", ""),
        ];
        let raw = build(
            &rows,
            false,
            &Sort {
                key: "amount".into(),
                desc: true,
            },
            20,
        )
        .unwrap();
        let body = query::body(&raw).unwrap();
        let terms = &body["query"]["bool"]["must"];
        assert_eq!(terms[0]["term"]["status"], "001");
        assert_eq!(terms[1]["bool"]["must_not"]["term"]["enabled"], false);
        assert_eq!(terms[2]["range"]["amount"], json!({"gte":4.5,"lte":24}));
        assert_eq!(terms[3]["match"]["title"], "下单");
        assert_eq!(body["sort"][0]["amount"], "desc");
        let cleared = query::body(&ordered(&raw, false, &Sort::default(), 20).unwrap()).unwrap();
        assert!(cleared.get("sort").is_none());
        assert_eq!(cleared["query"], body["query"]);
        assert_eq!(cleared["size"], 20);
        assert_eq!(cleared["from"], 0);
    }
    #[test]
    fn invalid_inputs_do_not_build_requests() {
        for c in [
            clause("", Kind::Unknown, Equal, "x", ""),
            clause("n", Kind::Number, Between, "9", "1"),
            clause("n", Kind::Number, Equal, "NaN", ""),
            clause("enabled", Kind::Boolean, Equal, "1", ""),
            clause("caption", Kind::Text, Equal, "no", ""),
            clause("created", Kind::Date, Less, "bad", ""),
        ] {
            assert!(build(&[c], false, &Sort::default(), 50).is_err());
        }
        assert!(!Kind::Text.sortable("title"));
        assert!(!Kind::Id.sortable("_id"));
        assert!(Kind::Number.sortable("amount"));
    }
    #[test]
    fn solr_q_and_fq_keep_their_native_syntax() {
        let raw = build(
            &[clause(
                "title:tool",
                Kind::Unknown,
                Equal,
                "status:failed",
                "",
            )],
            true,
            &Sort {
                key: "amount".into(),
                desc: false,
            },
            50,
        )
        .unwrap();
        let q = query::body(&raw).unwrap();
        assert_eq!(q["fq"], json!(["status:failed"]));
        assert_eq!(q["sort"], "amount asc");
        assert_eq!(q["q"], "title:tool");
        assert_eq!(q["rows"], 50);
        assert!(
            build(
                &[clause("x", Kind::Unknown, Equal, "{!dismax}bad", "")],
                true,
                &Sort::default(),
                50
            )
            .is_err()
        );
    }
    #[test]
    fn local_seconds_convert_to_utc_and_invalid_wall_time_is_rejected() {
        let east = jiff::tz::TimeZone::fixed(jiff::tz::offset(8));
        assert_eq!(
            in_zone("2026-12-25 00:00:00", &east).unwrap().to_string(),
            "2026-12-24T16:00:00Z"
        );
        assert!(in_zone("2026-02-29 12:00:00", &east).is_err());
        assert!(in_zone("2026-12-25 25:00:00", &east).is_err());
    }

    #[test]
    fn a_gap_or_fold_needs_an_explicit_offset_before_filtering() {
        // Use a fixed rule so this does not depend on the machine's own zone.
        let zone = jiff::tz::TimeZone::posix("EST5EDT,M3.2.0/2,M11.1.0/2").unwrap();
        assert!(in_zone("2026-03-08 02:30:00", &zone).is_err());
        assert!(in_zone("2026-11-01 01:30:00", &zone).is_err());
        for (input, utc) in [
            ("2026-03-08 03:30:00", "2026-03-08T07:30:00Z"),
            ("2026-11-01T01:30:00-04:00", "2026-11-01T05:30:00Z"),
            ("2026-11-01T01:30:00-05:00", "2026-11-01T06:30:00Z"),
        ] {
            assert_eq!(in_zone(input, &zone).unwrap().to_string(), utc);
        }
    }
}
