//! A V1 response owns both views. Only format visible table cells, and defer
//! pretty-printing JSON until the user opens the response or one document.
use crate::{Palette, Workbench};
use gpui::{prelude::*, *};
use gpui_component::scroll::ScrollableElement;
use serde_json::Value;
use std::{ops::Range, rc::Rc};

const MAX_COLUMNS: usize = 32;
const ID_WIDTH: f32 = 128.;

#[derive(Default)]
pub struct Grid {
    pub solr: bool,
    payload: Value,
    columns: Vec<String>,
    viewport: Viewport,
    visible: Range<usize>,
    json: bool,
    response: Option<JsonView>,
    document: Option<(usize, JsonView)>,
}

#[derive(Default)]
struct Viewport {
    x: ScrollHandle,
    y: UniformListScrollHandle,
}

impl Viewport {
    // Keep the header inside the horizontal scroller, above the virtual list.
    fn frame(&self, id: &'static str, width: f32, content: Div) -> Div {
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                div()
                    .id(id)
                    .size_full()
                    .overflow_x_scroll()
                    .track_scroll(&self.x)
                    .child(content.size_full().min_w(px(width)).flex().flex_col()),
            )
            .horizontal_scrollbar(&self.x)
            .vertical_scrollbar(&self.y)
    }
}

struct JsonView {
    viewport: Viewport,
    text: Rc<String>,
    lines: Rc<Vec<Range<usize>>>,
    width: f32,
}

impl JsonView {
    fn new(value: &Value) -> Self {
        let text = serde_json::to_string_pretty(value).expect("JSON value");
        let mut lines = Vec::new();
        let mut start = 0;
        let mut widest = 0;
        for line in text.lines() {
            // Split exceptionally long strings at character boundaries for
            // display only. Copy always uses the unmodified JSON text.
            let end = start + line.len();
            while end - start > 512 {
                let next = text.floor_char_boundary(start + 512);
                lines.push(start..next);
                widest = widest.max(next - start);
                start = next;
            }
            lines.push(start..end);
            widest = widest.max(end - start);
            start = end + 1;
        }
        Self {
            viewport: Viewport::default(),
            text: Rc::new(text),
            lines: Rc::new(lines),
            width: 72. + widest as f32 * 8.,
        }
    }

    fn render(&self, p: Palette) -> Div {
        let text = self.text.clone();
        let lines = self.lines.clone();
        let list = uniform_list("json-lines", lines.len(), move |range, _, _| {
            range
                .map(|i| {
                    div()
                        .flex()
                        .items_center()
                        .h(px(21.))
                        .whitespace_nowrap()
                        .child(
                            div()
                                .pr(px(12.))
                                .w(px(60.))
                                .text_right()
                                .text_color(p.muted)
                                .child((i + 1).to_string()),
                        )
                        .child(text[lines[i].clone()].to_string())
                })
                .collect()
        })
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .size_full()
        .track_scroll(&self.viewport.y);
        self.viewport.frame(
            "json-scroll",
            self.width,
            div()
                .bg(p.raised)
                .font_family("Consolas")
                .text_size(px(13.))
                .child(list),
        )
    }

    fn copy_button(&self, p: Palette) -> impl IntoElement + use<> {
        let text = self.text.clone();
        div()
            .id("copy-json")
            .px(px(8.))
            .py(px(3.))
            .rounded_md()
            .cursor_pointer()
            .text_color(p.accent)
            .hover(move |s| s.bg(p.soft))
            .child("复制")
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.as_ref().clone()));
            })
    }
}

fn hits(payload: &Value) -> &[Value] {
    payload["hits"].as_array().map_or(&[], Vec::as_slice)
}

fn column_width(name: &str) -> f32 {
    match name {
        "status" | "channel" | "amount" => 90.,
        "reason" => 108.,
        "created_at" => 210.,
        _ => 152.,
    }
}

fn format_cell(value: Option<&Value>) -> String {
    match value {
        None => "缺失".into(),
        // Keep a large text field out of the single-line layout engine. Both
        // JSON views still contain the complete original value.
        Some(Value::String(s)) if !s.is_empty() => {
            s[..s.floor_char_boundary(256)].replace(['\n', '\r', '\t'], " ")
        }
        Some(v) => v.to_string(),
    }
}

impl Grid {
    pub fn set(&mut self, payload: Value) {
        let mut columns = Vec::new();
        for hit in hits(&payload) {
            if let Some(fields) = hit["fields"].as_object() {
                for name in fields.keys() {
                    if !columns.contains(name) {
                        columns.push(name.clone());
                        if columns.len() == MAX_COLUMNS {
                            break;
                        }
                    }
                }
            }
            if columns.len() == MAX_COLUMNS {
                break;
            }
        }
        // Put the most useful order fields first even on a narrow workbench.
        let first = ["status", "created_at", "amount", "channel", "reason"];
        columns.sort_by_key(|name| first.iter().position(|&k| k == name).unwrap_or(first.len()));
        *self = Self {
            solr: self.solr,
            payload,
            columns,
            ..Self::default()
        };
    }

    pub fn payload(&self) -> &Value {
        &self.payload
    }

    pub fn toggle_json(&mut self) {
        self.json = !self.json;
        if self.json && self.response.is_none() {
            self.response = Some(JsonView::new(&self.payload));
        }
    }

    pub fn expand(&mut self, index: usize) {
        self.document = if self.document.as_ref().is_some_and(|(i, _)| *i == index) {
            None
        } else {
            hits(&self.payload)
                .get(index)
                .map(|hit| (index, JsonView::new(hit)))
        };
    }

    pub fn scroll_to(&mut self, index: usize) {
        if index < hits(&self.payload).len() {
            self.viewport
                .y
                .scroll_to_item_strict(index, ScrollStrategy::Center);
        }
    }

    #[cfg(feature = "probe")]
    pub fn views(&self) -> (bool, Option<usize>) {
        (self.json, self.document.as_ref().map(|x| x.0))
    }
    #[cfg(feature = "probe")]
    pub fn visible(&self) -> Range<usize> {
        self.visible.clone()
    }

    fn header(&self, p: Palette) -> Div {
        let cell = |name: &str, width| {
            div()
                .w(px(width))
                .flex_none()
                .px(px(12.))
                .truncate()
                .child(name.to_owned())
        };
        div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(30.))
            .border_b_1()
            .border_color(p.border)
            .bg(p.sidebar)
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.muted)
            .child(cell(if self.solr { "主键" } else { "_id" }, ID_WIDTH))
            .children(
                self.columns
                    .iter()
                    .map(|name| cell(name, column_width(name))),
            )
    }

    fn row(&self, index: usize, p: Palette, cx: &Context<Workbench>) -> Stateful<Div> {
        let hit = &self.payload["hits"][index];
        let selected = self.document.as_ref().is_some_and(|(i, _)| *i == index);
        div()
            .id(("hit", index))
            .flex()
            .items_center()
            .w_full()
            .h(px(33.))
            .cursor_pointer()
            .border_b_1()
            .border_color(p.border)
            .bg(if selected {
                p.soft
            } else if index.is_multiple_of(2) {
                p.raised
            } else {
                p.surface
            })
            .hover(move |s| s.bg(p.soft))
            .on_click(cx.listener(move |app, _, _, cx| {
                app.grid.expand(index);
                cx.notify();
            }))
            .child(
                div()
                    .w(px(ID_WIDTH))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(12.))
                    .text_color(p.accent)
                    .child(if selected { "⌄" } else { "›" })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family("Consolas")
                            .child(format_cell(hit.get("id"))),
                    ),
            )
            .children(self.columns.iter().map(|name| {
                let value = hit["fields"].get(name);
                let text = format_cell(value);
                let mut cell = div()
                    .w(px(column_width(name)))
                    .px(px(12.))
                    .flex_none()
                    .truncate();
                if name == "status" && matches!(text.as_str(), "failed" | "paid") {
                    let color = if text == "failed" { p.danger } else { p.accent };
                    cell = cell
                        .flex()
                        .gap(px(6.))
                        .items_center()
                        .text_color(color)
                        .child(div().size(px(6.)).rounded_full().bg(color));
                } else if value.is_none_or(Value::is_null) {
                    cell = cell.text_color(p.muted);
                }
                cell.child(text)
            }))
    }

    fn table(&self, cx: &Context<Workbench>, p: Palette) -> Div {
        let width = ID_WIDTH + self.columns.iter().map(|k| column_width(k)).sum::<f32>();
        let list = uniform_list(
            "hits",
            hits(&self.payload).len(),
            cx.processor(move |app, range: Range<usize>, _, cx| {
                app.grid.visible = range.clone();
                range.map(|index| app.grid.row(index, p, cx)).collect()
            }),
        )
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .flex_1()
        .min_h_0()
        .w_full()
        .track_scroll(&self.viewport.y);
        self.viewport.frame(
            "table-scroll",
            width,
            div().child(self.header(p)).child(list),
        )
    }

    fn inspector(&self, cx: &Context<Workbench>, p: Palette) -> Option<Div> {
        let (index, view) = self.document.as_ref()?;
        let id = format_cell(self.payload["hits"][*index].get("id"));
        Some(
            div()
                .w(relative(0.51))
                .min_w(px(222.))
                .h_full()
                .flex_none()
                .border_l_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_none()
                        .h(px(30.))
                        .px(px(8.))
                        .bg(p.soft)
                        .text_size(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(p.accent)
                                .child(format!("文档  {id}")),
                        )
                        .child(view.copy_button(p))
                        .child(
                            div()
                                .id("close-document")
                                .px(px(8.))
                                .cursor_pointer()
                                .child("收起")
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.grid.document = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(div().flex_1().min_h_0().child(view.render(p))),
        )
    }

    pub fn render(&self, cx: &mut Context<Workbench>, p: Palette) -> impl IntoElement + use<> {
        let count = hits(&self.payload).len();
        let relation = if self.payload["totalRelation"] == "gte" {
            "≥ "
        } else {
            ""
        };
        let tab = |label: &'static str, json| {
            let selected = self.json == json;
            div()
                .id(label)
                .flex_none()
                .cursor_pointer()
                .h_full()
                .flex()
                .items_center()
                .px(px(10.))
                .border_b_2()
                .border_color(if selected { p.accent } else { p.surface })
                .text_color(if selected { p.accent } else { p.muted })
                .font_weight(FontWeight::SEMIBOLD)
                .hover(move |s| s.text_color(p.accent))
                .child(label)
                .on_click(cx.listener(move |app, _, _, cx| {
                    if app.grid.json != json {
                        app.grid.toggle_json();
                        cx.notify();
                    }
                }))
        };
        let bar = div()
            .h(px(37.))
            .flex_none()
            .flex()
            .items_center()
            .px(px(6.))
            .border_b_1()
            .border_color(p.border)
            .bg(p.surface)
            .whitespace_nowrap()
            .child(tab("表格", false))
            .child(tab("JSON", true))
            .child(
                div()
                    .ml(px(12.))
                    .flex_1()
                    .min_w_0()
                    .text_color(p.muted)
                    .truncate()
                    .child(format!(
                        "命中 {relation}{}    返回 {count}",
                        self.payload["total"]
                    )),
            )
            .when(self.json, |bar| {
                bar.children(self.response.as_ref().map(|v| v.copy_button(p)))
            });
        let body = if self.json {
            self.response.as_ref().expect("cached JSON").render(p)
        } else if count == 0 {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .child("本次未返回文档，请检查筛选条件和分页范围")
        } else {
            div()
                .size_full()
                .flex()
                .overflow_hidden()
                .child(div().flex_1().min_w_0().h_full().child(self.table(cx, p)))
                .children(self.inspector(cx, p))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .text_color(p.ink)
            .text_size(px(13.))
            .bg(p.raised)
            .child(bar)
            .child(div().flex_1().min_h_0().child(body))
    }
}

#[cfg(test)]
mod tests {
    use super::{Grid, JsonView, Value, format_cell};
    use serde_json::json;

    #[test]
    fn table_distinguishes_values() {
        assert_eq!(format_cell(None), "缺失");
        assert_eq!(format_cell(Some(&Value::Null)), "null");
        assert_eq!(format_cell(Some(&json!(""))), "\"\"");
        assert_eq!(format_cell(Some(&json!(["retry"]))), "[\"retry\"]");
    }

    #[test]
    fn long_chinese_values_wrap_without_losing_text_in_json() {
        let value = json!({"region": "北京广州成都".repeat(300)});
        let view = JsonView::new(&value);
        assert!(format_cell(value.get("region")).len() <= 256);
        let formatted: String = view
            .lines
            .iter()
            .map(|line| &view.text[line.clone()])
            .collect();
        assert_eq!(formatted, view.text.replace('\n', ""));
        assert_eq!(serde_json::from_str::<Value>(&view.text).unwrap(), value);
    }

    #[test]
    fn new_result_invalidates_expansion_and_json() {
        let mut grid = Grid::default();
        grid.set(json!({"hits":[{"id":"ORD-20716", "fields":{"created_at":0,"status":"failed"}}]}));
        assert_eq!(grid.columns[0], "status");
        assert!(grid.response.is_none());
        grid.expand(0);
        grid.toggle_json();
        let response = grid.response.as_ref().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&response.text).unwrap(),
            *grid.payload()
        );
        assert!(grid.document.is_some());
        grid.set(json!({"hits":[]}));
        assert!(!grid.json && grid.document.is_none() && grid.response.is_none());
    }
}
