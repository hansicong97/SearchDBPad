//! A V1 response owns both views. Only format visible table cells, and defer
//! pretty-printing JSON until the user opens the response or one document.
use crate::{Palette, Workbench};
use gpui::{prelude::*, *};
use gpui_component::scroll::ScrollableElement;
use result::Content;
pub(crate) use result::count_text;
use searchdbpad_desktop::query::response::Original;
use serde_json::Value;
use std::{ops::Range, rc::Rc};

mod columns;
mod details;
mod projection;
mod result;
mod selection;
mod table;
pub(crate) use selection::Selection;
const GUTTER: f32 = 22.;
pub(crate) use columns::Adjust;
const MAX_COLUMNS: usize = 32;
const AVAILABLE: usize = 256;
const ID_WIDTH: f32 = 106.;

#[derive(Default)]
pub(crate) struct Pagination {
    pub previous: bool,
    pub next: bool,
    pub offset: u64,
    pub size: u64,
    pub ordinary: bool,
    pub overflow: bool,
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
        let ordinary = take > 0 && q.get("search_after").is_none() && q.get("collapse").is_none();
        let pageable = ordinary && !self.incomplete();
        let returned = hits(&self.payload).len() as u64;
        let exact = self.exact_total().is_some();
        let end = start.saturating_add(take);
        self.page = Pagination {
            previous: pageable && start > 0,
            next: pageable && end <= i32::MAX as u64 && returned >= take && (!exact || end < total),
            offset: start,
            size: take,
            ordinary,
            overflow: pageable && returned == 0 && exact && start > 0 && start >= total,
        };
    }
}
#[derive(Default)]
pub struct Grid {
    pub(crate) facts: searchdbpad_transport::QueryFacts,
    pub solr: bool,
    solr_key: Option<String>,
    unique_rows: std::cell::OnceCell<Vec<bool>>,
    payload: Value,
    original: Option<Original>,
    columns: Vec<String>,
    available: Vec<String>,
    projection: projection::Projection,
    prefs: columns::Preferences,
    pub(crate) page: Pagination,
    pub(crate) selection: Option<Selection>,
    pub(crate) order: crate::filters::Sort,
    row_order: Vec<usize>,
    active_anchor: crate::Trigger,
    resize: Option<(usize, f32, f32)>,
    viewport: Viewport,
    visible: Range<usize>,
    json: bool,
    response: Option<JsonView>,
    document: Option<(usize, JsonView)>,
    detail_json: bool,
    detail_fields: Vec<details::Field>,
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
    // Catalog and first page are concurrent. Only a schema for this exact
    // connection and target may identify a field as the Solr primary key.
    pub(crate) fn use_schema(&mut self, schema: &Value) {
        self.unique_rows.take();
        self.solr_key = if self.solr
            && schema["connectionId"].is_string()
            && schema["connectionId"] == self.payload["connectionId"]
            && schema["resourceName"].is_string()
            && schema["resourceName"] == self.payload["resourceName"]
        {
            schema["uniqueKey"].as_str().map(str::to_owned)
        } else {
            None
        };
    }
    pub(crate) fn cell(&self, index: usize, key: &str) -> Option<&Value> {
        let hit = hits(&self.payload).get(index)?;
        if key == "_id" {
            hit.get("id").filter(|v| !v.is_null()).or_else(|| {
                let key = self.solr_key.as_deref()?;
                hit.get("fields")?
                    .get(key)
                    .filter(|v| v.is_string() || v.is_number())
            })
        } else {
            self.projection.get(hit, key)
        }
    }

    pub(crate) fn page_values(&self, key: &str) -> Vec<String> {
        if self.incomplete() {
            return vec![];
        }
        let mut seen = std::collections::HashSet::new();
        (0..hits(&self.payload).len())
            .filter_map(|i| {
                let value = self.cell(i, key)?;
                let text = match value {
                    Value::Number(_) | Value::Bool(_) => value.to_string(),
                    Value::String(s)
                        if s.len() <= 512
                            && !s.trim().is_empty()
                            && !s.chars().any(char::is_control) =>
                    {
                        s.clone()
                    }
                    _ => return None,
                };
                seen.insert(text.clone()).then_some(text)
            })
            .take(100)
            .collect()
    }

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
        self.detail_json = false;
        self.detail_fields.clear();
        self.document = if self.document.as_ref().is_some_and(|(i, _)| *i == index) {
            None
        } else {
            self.detail_fields = self.read_fields(index);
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

    pub(crate) fn frozen(&self) -> impl Iterator<Item = (&str, f32)> {
        let offset = -f32::from(self.viewport.x.offset().x);
        self.frozen_at(
            offset,
            f32::from(self.viewport.x.bounds().size.width) - GUTTER,
        )
        .map(|(key, left)| (key, left + GUTTER))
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
    fn inspector(
        &self,
        cx: &Context<Workbench>,
        p: Palette,
        width: f32,
        tab: &crate::QueryTab,
    ) -> Option<Div> {
        let (index, view) = self.document.as_ref()?;
        let id = self
            .cell(*index, "_id")
            .map(|v| format_cell(Some(v)))
            .unwrap_or_default();
        let narrow = width < 620.;
        let can_manage = tab.current_document().is_some();
        Some(
            div()
                .when(narrow, |d| d.absolute().inset_0().occlude().w_full())
                .when(!narrow, |d| {
                    d.w(relative(0.42)).max_w(px(468.)).min_w(px(282.))
                })
                .bg(p.raised)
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
                                .child(format!("记录详情  {id}")),
                        )
                        .child(
                            div()
                                .id("document-actions")
                                .text_color(if can_manage { p.accent } else { p.muted })
                                .px(px(7.))
                                .child("管理")
                                .when(!can_manage, |d| {
                                    d.tooltip(crate::view::full_name(
                                        "需要完整结果和唯一的记录编号。".into(),
                                    ))
                                })
                                .when(can_manage, |d| {
                                    d.tab_index(0).cursor_pointer().on_click(cx.listener(
                                        |s, _, w, cx| {
                                            if s.tab().current_document().is_some() {
                                                s.open_panel(crate::Page::Documents, w, cx)
                                            }
                                        },
                                    ))
                                }),
                        )
                        .child(view.copy_button(p))
                        .child(
                            div()
                                .id("close-document")
                                .tab_index(0)
                                .px(px(8.))
                                .cursor_pointer()
                                .child("收起")
                                .on_click(
                                    cx.listener(|app, _, w, cx| app.show_details(false, w, cx)),
                                ),
                        ),
                )
                .child(
                    div()
                        // GPUI handles Tab as an action before raw key-down.
                        // Start navigation at the inspector, not the first ID.
                        .tab_index(0)
                        .tab_stop(false)
                        .track_focus(&tab.detail_focus)
                        .flex()
                        .flex_none()
                        .items_center()
                        .px(px(6.))
                        .h(px(36.))
                        .gap(px(4.))
                        .border_b_1()
                        .border_color(p.border)
                        .text_size(px(12.))
                        .children([false, true].into_iter().map(|json| {
                            p.button(if json { "detail-json" } else { "detail-fields" })
                                .child(if json { "原始 JSON" } else { "字段和值" })
                                .when(self.detail_json == json, |b| {
                                    b.bg(p.soft).text_color(p.accent)
                                })
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.tab_mut().grid.detail_json = json;
                                    s.tab().detail_focus.focus(w, cx);
                                    cx.notify();
                                }))
                        })),
                )
                .child(div().flex_1().min_h_0().child(if self.detail_json {
                    view.render(p)
                } else {
                    self.fields_panel(*index, p, cx)
                })),
        )
    }

    pub fn render(
        &self,
        cx: &mut Context<Workbench>,
        p: Palette,
        width: f32,
        tab: &crate::QueryTab,
        display: crate::view::DisplaySettings,
        mono: &'static str,
    ) -> impl IntoElement + use<> {
        let count = hits(&self.payload).len();
        let label = self.count_label();
        let extras = self.extras();
        let summary = if self.page.size == 0 {
            label.clone()
        } else if width < 650. || !self.page.ordinary {
            format!("{label}   本页 {count} 条")
        } else {
            format!(
                "{label}   本页 {count} 条   第 {} 页",
                self.page.offset / self.page.size + 1
            )
        };
        let size = self.page.size;
        let choose_size = crate::Trigger::default();
        let compact = width < 580.;
        let view_tab = |label: &'static str, json| {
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
                .px(px(if compact { 6. } else { 10. }))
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
            .child(view_tab("表格", false))
            .child(view_tab("JSON", true))
            .child(
                div()
                    .ml(px(if compact { 5. } else { 12. }))
                    .flex_1()
                    .min_w_0()
                    .text_color(p.muted)
                    .text_size(px(if compact { 12. } else { 13. }))
                    .truncate()
                    .id("response-count")
                    .tooltip(crate::view::full_name(summary.clone()))
                    .child(summary),
            )
            .when(!self.json, |bar| {
                bar.when(self.page.ordinary && !self.incomplete(), |bar| {
                    bar.child(
                        p.button("page-size")
                            .relative()
                            .aria_label("每页条数")
                            .child(choose_size.track())
                            .text_color(p.muted)
                            .px(px(5.))
                            .child(if compact {
                                format!("{size}/页 ▾")
                            } else {
                                format!("{size} 条 / 页 ▾")
                            })
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if s.composing(w, cx)
                                    || !s.can_run()
                                    || s.tab().state != crate::Status::Success
                                {
                                    return;
                                }
                                let choices = [20u64, 50, 100]
                                    .into_iter()
                                    .map(|n| {
                                        crate::Choice::new(
                                            format!("每页 {n} 条"),
                                            move |s, w, cx| {
                                                if n != size {
                                                    s.paging(0, Some(n), w, cx)
                                                }
                                            },
                                        )
                                        .checked(n == size)
                                    })
                                    .collect();
                                s.choices(choose_size.bounds(), 146., choices, cx);
                            })),
                    )
                })
                .children(
                    [("上一页", -1i8), ("下一页", 1i8), ("对比", 0i8)]
                        .into_iter()
                        .enumerate()
                        .filter(|(_, (_, by))| *by == 0 || self.page.ordinary && !self.incomplete())
                        .map(|(i, (label, by))| {
                            let enabled = match by {
                                -1 => self.page.previous,
                                1 => self.page.next,
                                _ => !self.incomplete(),
                            };
                            let node = div().id(("paging", i));
                            #[cfg(feature = "probe")]
                            let node = crate::studio::driver::mark(node, &("paging", i).into());
                            node.px(px(if compact { 5. } else { 7. }))
                                .aria_label(label)
                                .flex_none()
                                .text_color(if enabled { p.accent } else { p.muted })
                                .when(!enabled, |b| b.opacity(0.6))
                                .child(if compact {
                                    ["‹", "›", "对比"][i]
                                } else {
                                    label
                                })
                                .when(enabled, |b| {
                                    b.tab_index(0)
                                        .focus_visible(move |d| d.bg(p.soft))
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |s, _, w, cx| {
                                            if by == 0 {
                                                if s.tab().state == crate::Status::Success {
                                                    s.open_panel(crate::Page::Compare, w, cx)
                                                }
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
        let show_json = || {
            p.button("view-complete")
                .text_color(p.accent)
                .child("查看完整结果")
                .on_click(cx.listener(|s, _, _, cx| {
                    if matches!(
                        s.tab().state,
                        crate::Status::Success | crate::Status::Partial
                    ) && !s.tab().grid.json
                    {
                        s.tab_mut().grid.toggle_json();
                        cx.notify();
                    }
                }))
        };
        let body = if self.json {
            self.response.as_ref().expect("cached JSON").render(p)
        } else if count == 0 {
            let kind = self.content();
            let filtered = tab
                .browse
                .as_ref()
                .is_some_and(|b| b.applied.count(self.solr) > 0);
            let title = match kind {
                Content::Extras => format!("已返回{extras}"),
                Content::Count if self.facts.untracked => "本次未请求明细，也未统计总数".into(),
                Content::Count => "本次只统计数量".into(),
                Content::Partial => "本次没有返回明细，查询未完整执行。".into(),
                Content::Outside => "这一页没有记录".into(),
                Content::Empty if filtered || tab.browse.is_none() => "没有符合条件的记录".into(),
                Content::Empty => "当前没有可显示的记录".into(),
                _ => "本次没有返回记录".into(),
            };
            let change = kind == Content::Unknown
                || (kind == Content::Empty && (filtered || tab.browse.is_none()));
            let refresh = kind == Content::Empty && tab.browse.is_some() && !filtered;
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(7.))
                .text_color(p.muted)
                .child(
                    div()
                        .text_color(p.ink)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .when(kind == Content::Unknown, |d| {
                    d.child("请核对条件或分页范围。")
                })
                .when(kind == Content::Count && !self.facts.untracked, |d| {
                    d.child(label)
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(7.))
                        .justify_center()
                        .when(kind == Content::Extras, |d| d.child(show_json()))
                        .when(kind == Content::Partial || refresh, |d| {
                            d.child(
                                p.button("read-page-again")
                                    .text_color(p.accent)
                                    .child(if refresh { "刷新" } else { "重试" })
                                    .on_click(cx.listener(|s, _, w, cx| s.run(w, cx))),
                            )
                        })
                        .when(kind == Content::Empty && filtered, |d| {
                            d.child(
                                p.button("clear-empty-filters")
                                    .text_color(p.accent)
                                    .child("清除筛选和排序")
                                    .on_click(
                                        cx.listener(|s, _, w, cx| s.clear_filters(false, w, cx)),
                                    ),
                            )
                        })
                        .when(self.page.overflow, |d| {
                            d.child(
                                p.button("back-first")
                                    .text_color(p.accent)
                                    .child("回到第一页")
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.paging(0, Some(size), w, cx)
                                    })),
                            )
                        })
                        .when(change, |d| {
                            d.child(
                                p.button("adjust-filter")
                                    .text_color(p.accent)
                                    .child(if tab.browse.is_some() {
                                        "修改筛选"
                                    } else {
                                        "修改查询"
                                    })
                                    .on_click(cx.listener(|s, _, w, cx| s.edit_conditions(w, cx))),
                            )
                        }),
                )
        } else {
            div()
                .size_full()
                .relative()
                .flex()
                .overflow_hidden()
                .child(div().flex_1().min_w_0().h_full().child(self.table(
                    cx,
                    p,
                    tab,
                    display.types,
                    mono,
                    display.density,
                )))
                .children(self.inspector(cx, p, width, tab))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .text_color(p.ink)
            .text_size(px(13.))
            .bg(p.raised)
            .when(self.incomplete(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .bg(p.surface)
                        .text_color(p.danger)
                        .text_size(px(12.))
                        .px(px(10.))
                        .py(px(6.))
                        .child(
                            "结果可能不完整。仅可查看本次返回的内容，请重试后再翻页、编辑或对比。",
                        ),
                )
            })
            .when(!self.json && count > 0 && !extras.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .px(px(10.))
                        .gap(px(8.))
                        .text_color(p.muted)
                        .child(format!("同时返回了{extras}"))
                        .child(show_json()),
                )
            })
            .child(div().flex_1().min_h_0().child(body))
            .when(!self.json && count > 0 && tab.cells.open, |d| {
                d.child(tab.cell_view(p, width, cx))
            })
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
