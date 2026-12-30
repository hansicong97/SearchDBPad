use super::{GUTTER, Grid, ID_WIDTH, format_cell, hits};
use crate::{
    Choice, QueryTab, Workbench,
    filters::{CellFilter, Kind, Sort},
};
use gpui::{
    Bounds, ClipboardItem, Context, KeyDownEvent, Pixels, ScrollStrategy, Window, point, px,
};
use serde_json::Value;
use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    /// Index in the untouched server response, even when the page is sorted locally.
    pub index: usize,
    pub key: String,
    pub whole: bool,
}

// A page can contain different JSON types under an unmapped field.
// Give each type a stable rank so comparisons stay transitive.
fn value_rank(v: &Value) -> u8 {
    match v {
        Value::Bool(_) => 0,
        Value::Number(_) => 1,
        Value::String(_) => 2,
        Value::Array(_) => 3,
        Value::Object(_) => 4,
        Value::Null => 5,
    }
}

fn compare(a: Option<&Value>, b: Option<&Value>, desc: bool) -> Ordering {
    let a = a.filter(|v| !v.is_null());
    let b = b.filter(|v| !v.is_null());
    let (Some(x), Some(y)) = (a, b) else {
        return b.is_some().cmp(&a.is_some());
    };
    let order = match (x, y) {
        (Value::Number(a), Value::Number(b)) => {
            match (a.as_i64(), b.as_i64(), a.as_u64(), b.as_u64()) {
                (Some(a), Some(b), _, _) => a.cmp(&b),
                (_, _, Some(a), Some(b)) => a.cmp(&b),
                _ => a
                    .as_f64()
                    .partial_cmp(&b.as_f64())
                    .unwrap_or(Ordering::Equal),
            }
        }
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::String(a), Value::String(b)) => a.cmp(b),
        _ => value_rank(x).cmp(&value_rank(y)),
    };
    if desc { order.reverse() } else { order }
}

impl Grid {
    /// A response may repeat an ID across concrete indices or even within
    /// one index. Cache the uniqueness check for visible local-draft marks.
    pub(crate) fn unique_id(&self, index: usize) -> bool {
        self.unique_rows
            .get_or_init(|| {
                let rows = hits(&self.payload);
                let mut seen = std::collections::HashMap::new();
                let mut unique = vec![true; rows.len()];
                for (i, hit) in rows.iter().enumerate() {
                    let id = self.cell_text(i, "_id");
                    let index = hit["index"].as_str().unwrap_or_default();
                    if id.is_empty() {
                        unique[i] = false;
                    } else if let Some(other) = seen.insert((index, id), i) {
                        unique[i] = false;
                        unique[other] = false;
                    }
                }
                unique
            })
            .get(index)
            == Some(&true)
    }

    pub(crate) fn stable_id(&self, index: usize) -> Option<String> {
        self.unique_id(index).then(|| self.cell_text(index, "_id"))
    }

    pub(crate) fn inspected_record(&self) -> Option<(&Value, String)> {
        let index = self.selection.as_ref()?.index;
        if self.document.as_ref()?.0 != index || !self.table_available() || self.incomplete() {
            return None;
        }
        Some((self.inspected()?, self.stable_id(index)?))
    }

    pub(crate) fn table_available(&self) -> bool {
        !self.json && !hits(&self.payload).is_empty()
    }

    pub(crate) fn select(&mut self, index: usize, key: Option<&str>) {
        if index >= hits(&self.payload).len() {
            return;
        }
        let whole = key.is_none();
        let key = key
            .or_else(|| self.selection.as_ref().map(|s| s.key.as_str()))
            .filter(|key| self.columns.iter().any(|c| c == key))
            .unwrap_or("_id")
            .to_owned();
        self.selection = Some(Selection { index, key, whole });
        if self.document.as_ref().is_some_and(|(i, _)| *i != index) {
            self.expand(index);
        }
    }

    pub(crate) fn cell_text(&self, index: usize, key: &str) -> String {
        match self.cell(index, key) {
            Some(Value::String(s)) => s.clone(),
            Some(value) if value.is_object() || value.is_array() => {
                searchdbpad_desktop::query::pretty(value)
            }
            Some(value) => value.to_string(),
            None => String::new(),
        }
    }

    fn clipboard_text(&self, whole: bool) -> Option<String> {
        let s = self.selection.as_ref()?;
        if whole {
            if let Some(record) = self.original.as_ref().and_then(|o| o.record(s.index)) {
                return Some(crate::editor::response_text(record));
            }
            return hits(&self.payload)
                .get(s.index)
                .map(searchdbpad_desktop::query::pretty);
        }
        Some(self.cell_text(s.index, &s.key))
    }

    pub(super) fn source_index(&self, visible: usize) -> usize {
        self.row_order.get(visible).copied().unwrap_or(visible)
    }
    fn visual_index(&self, source: usize) -> usize {
        self.row_order
            .iter()
            .position(|i| *i == source)
            .unwrap_or(source)
    }

    fn local_sort(&mut self, order: Sort) {
        let mut indices = Vec::new();
        if !order.key.is_empty() {
            indices.extend(0..hits(&self.payload).len());
            indices.sort_by(|a, b| {
                compare(
                    self.cell(*a, &order.key),
                    self.cell(*b, &order.key),
                    order.desc,
                )
            });
        }
        self.order = order;
        self.row_order = indices;
        if self.selection.is_some() {
            self.reveal_selection();
        } else {
            self.viewport
                .y
                .scroll_to_item_strict(0, ScrollStrategy::Top);
        }
    }

    pub(crate) fn reveal_selection(&self) {
        if let Some(s) = &self.selection {
            self.viewport
                .y
                .scroll_to_item(self.visual_index(s.index), ScrollStrategy::Nearest);
        }
    }

    fn navigate(&mut self, dx: isize, dy: isize, whole: bool) {
        let Some(current) = &self.selection else {
            return;
        };
        let y = self
            .visual_index(current.index)
            .saturating_add_signed(dy)
            .min(hits(&self.payload).len().saturating_sub(1));
        let x = self
            .columns
            .iter()
            .position(|k| *k == current.key)
            .map_or(0, |i| i + 1)
            .saturating_add_signed(dx)
            .min(self.columns.len());
        let key = if x == 0 {
            "_id".to_owned()
        } else {
            self.columns[x - 1].clone()
        };
        self.select(self.source_index(y), (!whole).then_some(key.as_str()));
        self.viewport.y.scroll_to_item(y, ScrollStrategy::Nearest);
        if !whole {
            let start = if x == 0 {
                0.
            } else {
                ID_WIDTH
                    + self.columns[..x - 1]
                        .iter()
                        .map(|k| self.width(k))
                        .sum::<f32>()
            };
            let width = if x == 0 { ID_WIDTH } else { self.width(&key) };
            let view = f32::from(self.viewport.x.bounds().size.width) - GUTTER;
            let left = -f32::from(self.viewport.x.offset().x);
            let pinned = self.frozen().map(|(k, _)| self.width(k)).sum::<f32>();
            if view > 0. && !self.frozen().any(|(k, _)| k == key) {
                let next = if start < left + pinned {
                    (start - pinned).max(0.)
                } else if start + width > left + view {
                    (start + width - view).min(start)
                } else {
                    left
                };
                self.viewport.x.set_offset(point(px(-next), px(0.)));
            }
        }
    }
}

impl QueryTab {
    pub(crate) fn restore_panels(&mut self) {
        if !self.grid.table_available() || !(self.cells.open || self.cells.details) {
            return;
        }
        if self.grid.selection.is_none() && self.cells.open {
            let first = self
                .grid
                .visible
                .start
                .min(hits(&self.grid.payload).len() - 1);
            self.grid.select(self.grid.source_index(first), Some("_id"));
        }
        if self.grid.selection.is_none() {
            return;
        }
        self.grid.reveal_selection();
        if self.cells.details
            && self.grid.document.is_none()
            && let Some(s) = &self.grid.selection
        {
            self.grid.expand(s.index);
        }
    }
}

impl Workbench {
    pub(crate) fn select_grid(
        &mut self,
        index: usize,
        key: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing(w, cx) || self.confirm.is_some() || !self.tab().grid.table_available() {
            return;
        }
        self.tab_mut().grid.select(index, key);
        self.tab().grid_focus.focus(w, cx);
        self.sync_cell(w, cx);
        cx.notify();
    }

    pub(crate) fn show_details(&mut self, show: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.confirm.is_some() || !self.tab().grid.table_available() {
            return;
        }
        if show && self.tab().grid.selection.is_none() {
            self.shelf.note = "请先选择一条记录。".into();
            cx.notify();
            return;
        }
        if self.shelf.note == "请先选择一条记录。" {
            self.shelf.note.clear();
        }
        let tab = self.tab_mut();
        tab.cells.details = show;
        if !show {
            tab.grid.document = None;
            tab.grid.detail_fields.clear();
        } else {
            tab.restore_panels();
        }
        if tab.grid.document.is_some() {
            tab.detail_focus.focus(w, cx);
        } else {
            tab.grid_focus.focus(w, cx);
        }
        self.sync_cell(w, cx);
        cx.notify();
    }

    fn copy_grid(&mut self, whole: bool, cx: &mut Context<Self>) {
        if let Some(text) = self.tab().grid.clipboard_text(whole) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.shelf.note = if whole {
                "已复制整行"
            } else {
                "已复制单元格"
            }
            .into();
            cx.notify();
        }
    }

    pub(super) fn grid_menu(&mut self, anchor: Bounds<Pixels>, cx: &mut Context<Self>) {
        let tab = self.tab();
        let Some(selected) = &tab.grid.selection else {
            return;
        };
        let mut list = vec![];
        let key = selected.key.clone();
        if !selected.whole {
            list.push(Choice::new("复制单元格", |s, _, cx| {
                s.copy_grid(false, cx)
            }));
            let name = key.clone();
            list.push(
                Choice::new("复制字段名", move |s, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(name));
                    s.shelf.note = "已复制字段名".into();
                })
                .hint(key.chars().take(18).collect::<String>()),
            );
        }
        list.push(Choice::new("复制整行", |s, _, cx| {
            s.copy_grid(true, cx)
        }));
        if !selected.whole {
            list.push(Choice::divider());
            list.push(
                Choice::new("单元格编辑器", |s, w, cx| s.show_cell(true, w, cx))
                    .enabled(tab.state == crate::Status::Success),
            );
            if let Some(b) = &tab.browse
                && !tab.grid.solr
                && tab.state == crate::Status::Success
            {
                let source = tab.grid.cell(selected.index, &key);
                let kind = tab.kind(&key);
                let allowed = matches!(
                    kind,
                    Kind::Id | Kind::Keyword | Kind::Boolean | Kind::Number | Kind::Date
                ) && source
                    .is_some_and(|v| !v.is_null() && !v.is_object() && !v.is_array())
                    && !key.contains(['"', '[', ']']);
                let value = tab.grid.cell_text(selected.index, &key);
                let allowed = allowed
                    && !value.trim().is_empty()
                    && value.len() <= 65536
                    && !value.chars().any(char::is_control);
                let item = |label, action| {
                    let key = key.clone();
                    let value = value.clone();
                    Choice::new(label, move |s, w, cx| {
                        s.filter_cell(key, value, action, anchor, w, cx)
                    })
                    .enabled(
                        allowed
                            && (action != CellFilter::Exclude || kind != Kind::Date)
                            && if action == CellFilter::Append {
                                b.room(tab, cx)
                            } else {
                                self.can_run()
                            },
                    )
                };
                let hint = format_cell(source).chars().take(14).collect::<String>();
                list.push(Choice::divider());
                list.push(item("按此值筛选", CellFilter::Replace).hint(hint));
                list.push(item("排除此值", CellFilter::Exclude));
                list.push(item("添加到筛选条件", CellFilter::Append));
            }
        }
        list.push(Choice::divider());
        list.push(Choice::new("查看详情", |s, w, cx| {
            s.show_details(true, w, cx)
        }));
        self.choices(anchor, if selected.whole { 152. } else { 236. }, list, cx);
    }

    pub(super) fn header_menu(
        &mut self,
        key: String,
        anchor: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.tab().state != crate::Status::Success {
            return;
        }
        let order = &self.tab().grid.order;
        let current = order.key == key;
        let action = |text, desc: Option<bool>| {
            let key = key.clone();
            Choice::new(text, move |s, w, cx| s.header_sort(key, desc, w, cx))
                .checked(current && desc == Some(order.desc))
        };
        let list = vec![
            action("升序排列", Some(false)),
            action("降序排列", Some(true)),
            Choice::divider(),
            action("取消排序", None).enabled(current),
        ];
        self.choices(anchor, 152., list, cx);
    }
    pub(super) fn header_sort(
        &mut self,
        key: String,
        desc: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tab().state != crate::Status::Success
            || !self.tab().kind(&key).sortable(&key)
            || self.composing(w, cx)
            || self.confirm.is_some()
            || !self.tab().grid.table_available()
        {
            return;
        }
        let order = desc.map_or_else(Sort::default, |desc| Sort { key, desc });
        if self.tab().browse.is_some() {
            self.sort_browse(order, w, cx);
        } else {
            self.shelf.note = if order.key.is_empty() {
                "已恢复本页原顺序"
            } else {
                "仅排序当前页，查询内容未更改"
            }
            .into();
            self.tab_mut().grid.local_sort(order);
            cx.notify();
        }
    }

    pub(crate) fn grid_key(
        &mut self,
        ev: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let tab = self.tab();
        if self.home
            || self.confirm.is_some()
            || self.active().form
            || !tab.grid.table_available()
            || !(tab.grid_focus.is_focused(w) || tab.detail_focus.is_focused(w))
        {
            return false;
        }
        let Some(selection) = tab.grid.selection.as_ref() else {
            return false;
        };
        let key = &ev.keystroke;
        let mods = key.modifiers;
        let whole = selection.whole;
        match key.key.as_str() {
            "escape" if tab.cells.details => self.show_details(false, w, cx),
            "c" if mods.control && !mods.alt => self.copy_grid(whole, cx),
            "f10" if mods.shift => self.grid_menu(tab.grid.active_anchor.bounds(), cx),
            "enter" | "f2" if !whole && !mods.control && !mods.alt => {
                self.open_selected_cell(key.key == "f2", w, cx)
            }
            "space" | " " if mods.shift => self.select_grid(selection.index, None, w, cx),
            "left" | "right" | "up" | "down" | "home" | "end" if !mods.control && !mods.alt => {
                let (x, y) = match key.key.as_str() {
                    "left" => (-1, 0),
                    "right" => (1, 0),
                    "up" => (0, -1),
                    "home" => (isize::MIN, 0),
                    "end" => (isize::MAX, 0),
                    _ => (0, 1),
                };
                self.tab_mut().grid.navigate(x, y, whole && x == 0);
                self.sync_cell(w, cx);
                cx.notify();
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Grid, Sort};
    use serde_json::json;

    #[test]
    fn solr_uses_only_the_declared_key_for_the_current_target() {
        let mut g = Grid {
            solr: true,
            ..Grid::default()
        };
        let raw = json!({"connectionId":"a","resourceName":"orders","hits":[{"fields":{"id":"wrong","order_no":"0012"}},{"fields":{"order_no":45}}]});
        g.set(raw.clone());
        assert!(g.cell(0, "_id").is_none());
        let schema = json!({"connectionId":"a","resourceName":"orders","uniqueKey":"order_no"});
        g.select(0, Some("_id"));
        g.expand(0);
        assert!(g.inspected_record().is_none());
        for field in ["connectionId", "resourceName"] {
            let mut other = schema.clone();
            other[field] = "other".into();
            g.use_schema(&other);
            assert!(g.cell(0, "_id").is_none());
        }
        g.use_schema(&schema);
        assert_eq!(g.cell_text(0, "_id"), "0012");
        assert_eq!(g.cell_text(1, "_id"), "45");
        assert_eq!(g.inspected_record().unwrap().1, "0012");
        let sample = searchdbpad_desktop::query::Sample::from_response_ids(
            "orders".into(),
            "{}".into(),
            g.payload(),
            true,
            |i, _| g.stable_id(i),
        );
        assert_eq!(sample.compare(&sample).unwrap()["排名变化"], json!([]));
        g.facts.partial_results = true;
        assert!(g.inspected_record().is_none());
        assert_eq!(g.payload(), &raw);
    }
    #[test]
    fn mixed_fields_have_a_stable_order_with_missing_values_last() {
        let mut g = Grid::default();
        g.set(json!({"hits":[
            {"fields":{"n":12}},{"fields":{"n":"4"}},{"fields":{"n":true}},
            {"fields":{"n":2}},{"fields":{"n":null}},{"fields":{}},{"fields":{"n":2}}
        ]}));
        for (desc, indices) in [
            (false, [2, 3, 6, 0, 1, 4, 5]),
            (true, [1, 0, 3, 6, 2, 4, 5]),
        ] {
            g.local_sort(Sort {
                key: "n".into(),
                desc,
            });
            assert_eq!(g.row_order, indices);
        }
    }

    #[test]
    fn sorting_a_page_keeps_raw_records_and_cell_identity() {
        let mut g = Grid::default();
        let body = json!({"hits":[{"id":"A","fields":{"n":12}},{"id":"B","fields":{"n":2}},{"id":"C","fields":{"n":null}}]});
        g.set(body.clone());
        g.select(1, Some("n"));
        assert!(g.document.is_none());
        assert_eq!(g.clipboard_text(false).as_deref(), Some("2"));
        g.local_sort(Sort {
            key: "n".into(),
            desc: false,
        });
        assert_eq!(g.row_order, [1, 0, 2]);
        assert_eq!(g.payload(), &body);
        g.navigate(0, 1, false);
        assert_eq!(g.selection.as_ref().unwrap().index, 0);
        g.select(0, None);
        assert!(g.selection.as_ref().unwrap().whole);
        assert_eq!(g.selection.as_ref().unwrap().key, "n");
        assert!(g.clipboard_text(true).unwrap().contains("\"A\""));
        g.local_sort(Sort::default());
        assert_eq!(g.source_index(0), 0);
        assert!(g.document.is_none());
    }
}
