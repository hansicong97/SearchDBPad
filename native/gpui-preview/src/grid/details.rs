//! A shallow view of one server record. Never read from a cell editor,
//! flattened table paths or a locally sorted row number.
use super::*;
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet};

const MAX_FIELDS: usize = 256;

pub(super) struct Field {
    name: String,
    display: String,
    copy: Option<String>,
    nested: bool,
    section: bool,
}

impl Field {
    fn heading(name: &str) -> Self {
        Self {
            name: name.into(),
            display: String::new(),
            copy: None,
            nested: false,
            section: true,
        }
    }
    fn entry(name: &str, v: Option<&Value>, number: Option<&str>) -> Self {
        let nested = v.is_some_and(|v| v.is_object() || v.is_array());
        let (mut display, copy) = match v {
            None => ("缺失".into(), None),
            Some(Value::Array(items)) => (format!("数组 · {} 项  ›", items.len()), None),
            Some(Value::Object(items)) => (format!("对象 · {} 项  ›", items.len()), None),
            Some(_) if let Some(number) = number => {
                let token = number.to_owned();
                (token.clone(), Some(token))
            }
            Some(Value::String(s)) if s.is_empty() => {
                ("空字符串  \"\"".into(), Some(String::new()))
            }
            Some(Value::String(s)) => (s.clone(), Some(s.clone())),
            Some(v) => (v.to_string(), Some(v.to_string())),
        };
        // Bound layout even for a single enormous log field. Copy preserves
        // its full value and the JSON tab retains the original spelling.
        if display.len() > 1024 {
            display.truncate(display.floor_char_boundary(1024));
            display.push('…');
        }
        Self {
            name: name.to_owned(),
            display,
            copy,
            nested,
            section: false,
        }
    }
}

// RawValue borrows the selected record only. Numbers in the table projection
// can be numeric strings, or lose their lexical form at the V1 boundary.
fn tokens(record: &str, solr: bool) -> BTreeMap<String, &RawValue> {
    let Ok(root) = serde_json::from_str::<BTreeMap<String, &RawValue>>(record) else {
        return BTreeMap::new();
    };
    if solr {
        root
    } else {
        root.get("_source")
            .and_then(|v| serde_json::from_str(v.get()).ok())
            .unwrap_or_default()
    }
}

impl Grid {
    pub(super) fn read_fields(&self, index: usize) -> Vec<Field> {
        let Some(hit) = hits(&self.payload).get(index) else {
            return vec![];
        };
        let mut out = vec![];
        if hit["sourceUnavailable"] == true {
            out.push(Field::heading("未返回原始字段"));
        } else {
            let source = &hit["fields"];
            let fields = tokens(
                self.original
                    .as_ref()
                    .and_then(|o| o.record(index))
                    .unwrap_or(""),
                self.solr,
            );
            // First show the current record, then missing fields known from
            // this same page. A dotted literal is never split into a path.
            let names = source.as_object().into_iter().flat_map(|o| o.keys());
            for name in names.take(MAX_FIELDS) {
                let number = fields.get(name).map(|v| v.get()).filter(|s| {
                    s.starts_with('-') || s.as_bytes().first().is_some_and(u8::is_ascii_digit)
                });
                out.push(Field::entry(name, source.get(name), number));
            }
            if out.is_empty() {
                out.push(Field::heading("原始字段为空"));
            }
            let mut missing = BTreeSet::new();
            for row in hits(&self.payload) {
                if missing.len() + out.len() >= MAX_FIELDS {
                    break;
                }
                if let Some(fields) = row["fields"].as_object() {
                    for name in fields.keys() {
                        if source.get(name).is_none() {
                            missing.insert(name);
                        }
                        if missing.len() + out.len() >= MAX_FIELDS {
                            break;
                        }
                    }
                }
            }
            out.extend(missing.into_iter().map(|k| Field::entry(k, None, None)));
        }
        if let Some(stored) = hit["storedFields"].as_object().filter(|s| !s.is_empty()) {
            out.push(Field::heading("存储字段"));
            out.extend(
                stored
                    .iter()
                    .take(MAX_FIELDS)
                    .map(|(k, v)| Field::entry(k, Some(v), None)),
            );
        }
        if out.len() >= MAX_FIELDS {
            out.push(Field::heading("更多字段请查看原始 JSON"));
        }
        if !self.solr {
            let metadata = [
                ("index", "_index"),
                ("id", "_id"),
                ("score", "_score"),
                ("type", "_type"),
                ("version", "_version"),
            ];
            if metadata.iter().any(|(k, _)| hit.get(*k).is_some()) {
                out.push(Field::heading("记录元数据"));
                for (k, name) in metadata {
                    if let Some(value) = hit.get(k) {
                        out.push(Field::entry(name, Some(value), None));
                    }
                }
            }
        }
        out
    }

    pub(super) fn fields_panel(&self, index: usize, p: Palette, cx: &Context<Workbench>) -> Div {
        let rows = self.detail_fields.iter().enumerate().map(|(i, field)| {
            if field.section {
                return div()
                    .px(px(10.))
                    .py(px(6.))
                    .bg(p.surface)
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(field.name.clone())
                    .into_any_element();
            }
            let copy = field.copy.is_some();
            let nested = field.nested;
            let title = if nested {
                "查看原始 JSON"
            } else {
                "复制字段值"
            };
            div()
                .id(("record-value", i))
                .flex()
                .items_start()
                .gap(px(8.))
                .px(px(10.))
                .py(px(7.))
                .text_size(px(12.))
                .line_height(px(18.))
                .border_b_1()
                .border_color(p.border)
                .when(copy || nested, |d| {
                    d.tab_index(0)
                        .cursor_pointer()
                        .focus_visible(move |b| b.bg(p.soft))
                        .hover(move |b| b.bg(p.surface))
                        .aria_label(format!("{title} {}", field.name))
                        .tooltip(crate::view::full_name(title.into()))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let grid = &mut s.tab_mut().grid;
                            if !grid.document.as_ref().is_some_and(|(row, _)| *row == index) {
                                return;
                            }
                            if nested {
                                grid.detail_json = true;
                                s.tab().detail_focus.focus(w, cx);
                            } else if let Some(value) =
                                grid.detail_fields.get(i).and_then(|f| f.copy.as_ref())
                            {
                                cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                                s.shelf.note = "已复制字段值。".into();
                            }
                            cx.notify();
                        }))
                })
                .child(
                    div()
                        .w(relative(0.36))
                        .min_w_0()
                        .text_color(p.muted)
                        .child(field.name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(if nested {
                            p.accent
                        } else if !copy {
                            p.muted
                        } else {
                            p.ink
                        })
                        .child(field.display.clone()),
                )
                .into_any_element()
        });
        div().size_full().child(
            div()
                .id(("record-fields", index))
                .size_full()
                .overflow_y_scroll()
                .children(rows),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Grid;
    use serde_json::json;
    #[test]
    fn shallow_fields_preserve_literal_paths_numbers_missing_and_storage_boundaries() {
        let mut grid = Grid::default();
        let raw = r#"{"hits":{"hits":[{"_source":{"big":9007199254740993,"n":2.50e+1}},{}]}}"#;
        grid.set_response(json!({"hits":[{"id":"ABC","fields":{"a.b":0,"a":{"b":1},"big":"9007199254740993","n":25,"empty":"","list":[1,2,3],"note":null,"flag":false,"_id":"source"},"storedFields":{"a.b":["v"]}},{"fields":{"elsewhere":1}}]}),raw.into());
        let v = grid.read_fields(0);
        let field = |name: &str| v.iter().find(|f| f.name == name).unwrap();
        for (key, value) in [
            ("a.b", "0"),
            ("big", "9007199254740993"),
            ("n", "2.50e+1"),
            ("note", "null"),
            ("flag", "false"),
            ("elsewhere", "缺失"),
        ] {
            assert_eq!(field(key).display, value);
        }
        assert!(field("empty").display.contains("空字符串"));
        assert!(field("a").nested && field("list").display.contains("3 项"));
        assert_eq!(v.iter().filter(|f| f.name == "_id").count(), 2);
        assert!(v.iter().any(|f| f.name == "存储字段"));
    }
    #[test]
    fn no_source_is_explicit_and_solr_uses_the_entire_server_document() {
        let mut grid = Grid::default();
        grid.set(json!({"hits":[{"sourceUnavailable":true,"fields":{},"storedFields":{"x":[1]}}]}));
        assert_eq!(grid.read_fields(0)[0].name, "未返回原始字段");
        grid.solr = true;
        grid.set_response(
            json!({"hits":[{"fields":{"reason":"timeout","v":"12345678901234567890"}}]}),
            r#"{"response":{"docs":[{"v":12345678901234567890}]}}"#.into(),
        );
        let v = grid.read_fields(0);
        assert_eq!(v[0].display, "timeout");
        assert_eq!(v[1].display, "12345678901234567890");
        assert!(!v.iter().any(|v| v.section));
    }
}
