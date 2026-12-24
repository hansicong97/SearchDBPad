//! A V1 response owns both views. Only format visible table cells, and defer
//! pretty-printing JSON until the user opens the response or one document.
use crate::{Palette, Workbench};
use gpui::{prelude::*, *};
use gpui_component::scroll::ScrollableElement;
use searchdbpad_desktop::query::response::Original;
use serde_json::Value;
use std::{ops::Range, rc::Rc};

mod columns;
mod projection;
pub(crate) use columns::Adjust;
const MAX_COLUMNS: usize = 32;
const AVAILABLE: usize = 256;
const ID_WIDTH: f32 = 128.;

#[derive(Default)]
pub(crate) struct Pagination {
    pub previous: bool,
    pub next: bool,
    pub offset: u64,
    pub size: u64,
}
impl Grid {
    pub(crate) fn set_paging(&mut self, text: &str) {
        let Ok(q) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let (offset, size, default) = if self.solr {
            ("start", "rows", 20)
        } else {
            ("from", "size", 10)
        };
        let start = q[offset].as_u64().unwrap_or(0);
        let take = q[size].as_u64().unwrap_or(default);
        let total = self.payload["total"].as_u64().unwrap_or_default();
        let pageable = take > 0 && q.get("search_after").is_none();
        let returned = hits(&self.payload).len() as u64;
        let exact = self.payload["totalRelation"] == "eq" && q.get("collapse").is_none();
        let end = start.saturating_add(take);
        self.page = Pagination {
            previous: pageable && start > 0,
            next: pageable && end <= i32::MAX as u64 && returned >= take && (!exact || end < total),
            offset: start,
            size: take,
        };
    }
}
#[derive(Default)]
pub struct Grid {
    pub solr: bool,
    payload: Value,
    original: Option<Original>,
    columns: Vec<String>,
    available: Vec<String>,
    projection: projection::Projection,
    prefs: columns::Preferences,
    pub(crate) page: Pagination,
    resize: Option<(usize, f32, f32)>,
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

pub(super) struct JsonView {
    viewport: Viewport,
    text: Rc<String>,
    lines: Rc<Vec<Range<usize>>>,
    width: f32,
}

impl JsonView {
    pub(super) fn new(value: &Value) -> Self {
        Self::from_text(serde_json::to_string_pretty(value).expect("JSON value"))
    }

    fn server(source: &str) -> Self {
        Self::from_text(crate::editor::response_text(source))
    }

    fn from_text(text: String) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        let mut widest = 0;
        for line in text.split('\n') {
            // Split exceptionally long strings at character boundaries for
            // display only. Copy always uses the unmodified JSON text.
            let next_line = start + line.len() + 1;
            let end = start + line.trim_end_matches('\r').len();
            while end - start > 512 {
                let next = text.floor_char_boundary(start + 512);
                lines.push(start..next);
                widest = widest.max(next - start);
                start = next;
            }
            lines.push(start..end);
            widest = widest.max(end - start);
            start = next_line;
        }
        Self {
            viewport: Viewport::default(),
            text: Rc::new(text),
            lines: Rc::new(lines),
            width: 72. + widest as f32 * 8.,
        }
    }

    pub(super) fn render(&self, p: Palette) -> Div {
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

    pub(super) fn copy_button(&self, p: Palette) -> impl IntoElement + use<> {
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
    pub fn set_response(&mut self, payload: Value, original: String) {
        self.set(payload);
        self.original = Some(Original::new(original, self.solr));
    }

    fn set(&mut self, payload: Value) {
        let projection = projection::Projection::read(&payload, self.solr);
        let columns = projection.names();
        *self = Self {
            solr: self.solr,
            payload,
            projection,
            available: columns,
            prefs: std::mem::take(&mut self.prefs),
            ..Self::default()
        };
        self.apply_columns();
    }

    pub fn payload(&self) -> &Value {
        &self.payload
    }

    pub fn toggle_json(&mut self) {
        self.json = !self.json;
        if self.json && self.response.is_none() {
            self.response = Some(match &self.original {
                Some(data) => JsonView::server(data.text()),
                None => JsonView::new(&self.payload),
            });
        }
    }

    pub fn inspected(&self) -> Option<&Value> {
        self.document
            .as_ref()
            .map(|(i, _)| &self.payload["hits"][*i])
    }
    pub fn expand(&mut self, index: usize) {
        self.document = if self.document.as_ref().is_some_and(|(i, _)| *i == index) {
            None
        } else {
            hits(&self.payload).get(index).map(|hit| {
                let view = match self.original.as_ref().and_then(|data| data.record(index)) {
                    Some(record) => JsonView::server(record),
                    None => JsonView::new(hit),
                };
                (index, view)
            })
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
    pub fn original_views(&self) -> (bool, bool) {
        // Keep the test bridge free of server bodies. Assert the visible text
        // parses back to the actual response or the selected server record.
        let Some(data) = &self.original else {
            return (false, false);
        };
        let matches = |view: &JsonView, text: &str| {
            matches!(
                (serde_json::from_str::<Value>(view.text.as_str()), serde_json::from_str::<Value>(text)),
                (Ok(shown), Ok(expected)) if shown == expected
            )
        };
        let record = !self.json
            && self.document.as_ref().is_some_and(|(index, view)| {
                data.record(*index).is_some_and(|row| matches(view, row))
            });
        let response = self.json
            && self
                .response
                .as_ref()
                .is_some_and(|view| matches(view, data.text()));
        (record, response)
    }

    #[cfg(feature = "probe")]
    pub fn views(&self) -> (bool, Option<usize>) {
        (self.json, self.document.as_ref().map(|x| x.0))
    }
    #[cfg(feature = "probe")]
    pub fn move_across(&self, x: f32) {
        self.viewport.x.set_offset(point(px(-x), px(0.)));
    }
    #[cfg(feature = "probe")]
    pub fn across(&self) -> f32 {
        (-self.viewport.x.offset().x).into()
    }
    #[cfg(feature = "probe")]
    pub fn visible(&self) -> Range<usize> {
        self.visible.clone()
    }

    fn header(
        &self,
        p: Palette,
        cx: &Context<Workbench>,
        schema: &Value,
        mono: &'static str,
    ) -> Div {
        let fields = schema["fields"].as_array().map_or(&[][..], Vec::as_slice);
        let cell = |name: &str, width| {
            let kind = fields
                .iter()
                .find(|v| v["name"] == name)
                .and_then(|v| v["type"].as_str())
                .unwrap_or("");
            div()
                .w(px(width))
                .flex_none()
                .px(px(12.))
                .truncate()
                .child(name.to_owned())
                .when(!kind.is_empty(), |b| {
                    b.child(
                        div()
                            .font_family(mono)
                            .font_weight(FontWeight::NORMAL)
                            .text_size(px(11.))
                            .text_color(p.muted)
                            .child(kind.to_string()),
                    )
                })
        };
        div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(if schema.is_null() { 32. } else { 45. }))
            .border_b_1()
            .border_color(p.border)
            .bg(p.sidebar)
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.muted)
            .child(cell(if self.solr { "主键" } else { "_id" }, ID_WIDTH))
            .children(self.columns.iter().enumerate().map(|(i, name)| {
                let handle = div().id(("resize-column", i));
                #[cfg(feature = "probe")]
                let handle = crate::studio::driver::mark(handle, &("resize-column", i).into());
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .h_full()
                    .child(cell(name, self.width(name) - 6.))
                    .child(
                        handle
                            .cursor(CursorStyle::ResizeColumn)
                            .w(px(6.))
                            .h_full()
                            .flex_none()
                            .hover(move |t| t.bg(p.accent))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                                    let g = &mut s.tab_mut().grid;
                                    if let Some(k) = g.columns.get(i) {
                                        if e.click_count == 2 {
                                            g.prefs.reset_width(k);
                                        } else {
                                            g.resize = Some((i, e.position.x.into(), g.width(k)));
                                        }
                                    }
                                    w.prevent_default();
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            ),
                    )
            }))
            .children(
                self.frozen()
                    .map(|(name, left)| self.fixed(name, left, name.to_owned(), p)),
            )
    }

    fn row(
        &self,
        index: usize,
        p: Palette,
        density: usize,
        cx: &Context<Workbench>,
    ) -> Stateful<Div> {
        let hit = &self.payload["hits"][index];
        let selected = self.document.as_ref().is_some_and(|(i, _)| *i == index);
        #[cfg(not(feature = "probe"))]
        let key_cell = div();
        #[cfg(feature = "probe")]
        let key_cell = crate::studio::driver::mark(
            div().id(("result-row", index)),
            &("result-row", index).into(),
        );
        div()
            .id(("hit", index))
            .flex()
            .items_center()
            .w_full()
            .h(px([25., 30., 38.][density]))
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
                app.tab_mut().grid.expand(index);
                cx.notify();
            }))
            .child(
                key_cell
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
                let value = self.projection.get(hit, name);
                let text = format_cell(value);
                let mut cell = div()
                    .w(px(self.width(name)))
                    .border_r_1()
                    .border_color(p.border)
                    .px(px(12.))
                    .flex_none()
                    .truncate();
                if name == "status"
                    && matches!(text.as_str(), "failed" | "paid" | "pending" | "cancelled")
                {
                    let color = match text.as_str() {
                        "failed" => p.danger,
                        "pending" => rgb(0xbd790e),
                        "cancelled" => p.muted,
                        _ => p.accent,
                    };
                    cell = cell
                        .flex()
                        .gap(px(6.))
                        .items_center()
                        .text_color(color)
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .gap(px(5.))
                                .items_center()
                                .rounded_full()
                                .px(px(9.))
                                .bg(Rgba { a: 0.1, ..color })
                                .child(div().size(px(5.)).rounded_full().bg(color))
                                .child(text),
                        );
                    return cell;
                } else if value.is_none_or(Value::is_null) {
                    cell = cell.text_color(p.muted);
                }
                cell.child(text)
            }))
            .children(self.frozen().map(|(name, left)| {
                self.fixed(name, left, format_cell(self.projection.get(hit, name)), p)
            }))
    }

    pub(crate) fn frozen(&self) -> impl Iterator<Item = (&str, f32)> {
        let offset = -f32::from(self.viewport.x.offset().x);
        self.frozen_at(offset, self.viewport.x.bounds().size.width.into())
    }

    fn fixed(&self, key: &str, left: f32, text: String, p: Palette) -> Div {
        div()
            .absolute()
            .left(px(left))
            .top_0()
            .h_full()
            .flex()
            .items_center()
            .px(px(12.))
            .w(px(self.width(key)))
            .bg(p.soft)
            .border_r_1()
            .border_color(p.border)
            .text_color(p.accent)
            .child(div().w_full().truncate().child(text))
    }
    pub(crate) fn drag_column(&mut self, x: Option<f32>) -> bool {
        let Some((i, from, start)) = self.resize else {
            return false;
        };
        let Some(x) = x else {
            self.resize = None;
            return false;
        };
        if let Some(name) = self.columns.get(i) {
            self.prefs.set_width(name, start + x - from);
        }
        true
    }
    fn table(
        &self,
        cx: &Context<Workbench>,
        p: Palette,
        schema: &Value,
        mono: &'static str,
        density: usize,
    ) -> Div {
        let width = ID_WIDTH + self.columns.iter().map(|k| self.width(k)).sum::<f32>();
        let list = uniform_list(
            "hits",
            hits(&self.payload).len(),
            cx.processor(move |app, range: Range<usize>, _, cx| {
                app.tab_mut().grid.visible = range.clone();
                range
                    .map(|index| app.tab().grid.row(index, p, density, cx))
                    .collect()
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
            div().child(self.header(p, cx, schema, mono)).child(list),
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
                        .child(
                            div()
                                .id("document-actions")
                                .cursor_pointer()
                                .text_color(p.accent)
                                .px(px(7.))
                                .child("管理")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.open_panel(crate::Page::Documents, w, cx)
                                })),
                        )
                        .child(view.copy_button(p))
                        .child(
                            div()
                                .id("close-document")
                                .px(px(8.))
                                .cursor_pointer()
                                .child("收起")
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.tab_mut().grid.document = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(div().flex_1().min_h_0().child(view.render(p))),
        )
    }

    pub fn render(
        &self,
        cx: &mut Context<Workbench>,
        p: Palette,
        width: f32,
        schema: &Value,
        mono: &'static str,
        density: usize,
    ) -> impl IntoElement + use<> {
        let count = hits(&self.payload).len();
        let relation = if self.payload["totalRelation"] == "gte" {
            "≥ "
        } else {
            ""
        };
        let tab = |label: &'static str, json| {
            let selected = self.json == json;
            let node = div().id(label);
            #[cfg(feature = "probe")]
            let node =
                crate::studio::driver::mark(node, &("result-view", usize::from(json)).into());
            node.flex_none()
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
                    if app.tab().grid.json != json {
                        app.tab_mut().grid.toggle_json();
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
                    .child(if width < 540. || self.page.size == 0 {
                        format!("命中 {relation}{}    返回 {count}", self.payload["total"])
                    } else {
                        format!(
                            "命中 {relation}{}    返回 {count}    第 {} 页",
                            self.payload["total"],
                            (self.page.offset / self.page.size).saturating_add(1)
                        )
                    }),
            )
            .when(!self.json, |bar| {
                bar.child(
                    div()
                        .text_color(p.muted)
                        .child(format!("{} 条 / 页", self.page.size)),
                )
                .children(
                    [("上一页", -1i8), ("下一页", 1i8), ("对比", 0i8)]
                        .into_iter()
                        .enumerate()
                        .map(|(i, (label, by))| {
                            let enabled = match by {
                                -1 => self.page.previous,
                                1 => self.page.next,
                                _ => true,
                            };
                            let node = div().id(("paging", i));
                            #[cfg(feature = "probe")]
                            let node = crate::studio::driver::mark(node, &("paging", i).into());
                            node.px(px(if width < 440. { 5. } else { 7. }))
                                .flex_none()
                                .text_color(if enabled { p.accent } else { p.muted })
                                .when(!enabled, |b| b.opacity(0.6))
                                .child(if width < 440. {
                                    ["‹", "›", "对比"][i]
                                } else {
                                    label
                                })
                                .when(enabled, |b| {
                                    b.cursor_pointer().on_click(cx.listener(move |s, _, w, cx| {
                                        if by == 0 {
                                            s.open_panel(crate::Page::Compare, w, cx)
                                        } else {
                                            s.paging(by, None, w, cx)
                                        }
                                    }))
                                })
                        }),
                )
            })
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
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(self.table(cx, p, schema, mono, density)),
                )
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
            .child(div().flex_1().min_h_0().child(body))
            .child(bar)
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
    fn original_json_and_row_keep_server_semantics_without_polluting_the_table() {
        let mut g = Grid::default();
        let payload = json!({"hits":[{"id":"r", "fields":{"label":"北京"}}]});
        let raw = r#"{"took":42,"_shards":{"successful":2},"hits":{"total":1,"hits":[{"_id":"r","_score":2.300e+00,"_source":{"label":"\u5317京"}}]}}"#;
        g.set_response(payload.clone(), raw.into());
        assert!(g.response.is_none() && g.document.is_none());
        g.expand(0);
        let hit = &g.document.as_ref().unwrap().1.text;
        assert!(hit.contains("2.300e+00") && hit.contains(r#"\u5317京"#));
        assert_eq!(g.inspected().unwrap()["fields"]["label"], "北京");
        g.toggle_json();
        let full = &g.response.as_ref().unwrap().text;
        assert!(full.contains("_shards") && full.contains("2.300e+00"));
        assert_eq!(
            serde_json::from_str::<Value>(full).unwrap(),
            serde_json::from_str::<Value>(raw).unwrap()
        );
        assert_eq!(g.payload(), &payload);
        g.solr = true;
        g.set_response(
            json!({"hits":[{"id":"a"}]}),
            r#"{"response":{"docs":[{"sku":"a","_version_":9999999999999999999}]}}"#.into(),
        );
        assert!(g.response.is_none() && g.document.is_none());
        g.expand(0);
        assert!(
            g.document
                .as_ref()
                .unwrap()
                .1
                .text
                .contains("9999999999999999999")
        );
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
