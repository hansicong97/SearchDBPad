//! Per-tab, in-memory copies. No code in this module mutates the response,
//! invokes a write operation or serializes a cell into the account store.
use super::*;
use crate::{
    filters::{Kind, in_zone, local_date, number},
    grid::Grid,
};
use std::{collections::HashMap, fmt::Write};

mod controls;

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    connection: String,
    resource: String,
    index: String,
    id: String,
    field: String,
    // An anonymous hit cannot be matched to the same visual position after a refresh.
    anonymous: Option<(u64, usize)>,
}

impl Key {
    fn new(grid: &Grid, index: usize, field: &str) -> Self {
        let payload = grid.payload();
        let hit = &payload["hits"][index];
        let id = grid.cell_text(index, "_id");
        Self {
            connection: payload["connectionId"].as_str().unwrap_or_default().into(),
            resource: payload["resourceName"].as_str().unwrap_or_default().into(),
            index: hit["index"].as_str().unwrap_or_default().into(),
            anonymous: (!grid.unique_id(index) || grid.cell(index, field).is_none())
                .then(|| (payload["requestSeq"].as_u64().unwrap_or_default(), index)),
            id,
            field: field.into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Discard,
    Delete,
}

enum Buffer {
    Text(Entity<EditorState>),
    Input(Entity<InputState>),
}
impl Buffer {
    fn value(&self, cx: &App) -> SharedString {
        match self {
            Self::Text(v) => v.read(cx).value(),
            Self::Input(v) => v.read(cx).value(),
        }
    }
    fn focus(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Text(v) => v.focus_handle(cx),
            Self::Input(v) => v.focus_handle(cx),
        }
    }
}

pub(crate) struct CellDock {
    pub(crate) open: bool,
    pub(crate) details: bool,
    pub(super) height: f32,
    pub(super) drag: Option<(f32, f32)>,
    drafts: HashMap<Key, String>,
    edits: HashMap<Key, String>,
    // Retain revoked copies for explicit discard on close or reconnect.
    // Active cell lookup only ever reads drafts and edits.
    isolated: Vec<HashMap<Key, String>>,
    shown: Option<Key>,
    resume: Option<(Key, bool)>,
    buffer: Option<Buffer>,
    editing: bool,
    hex: bool,
    wrap: bool,
    original: bool,
    ask: Option<Ask>,
    message: String,
}
const HEIGHT: f32 = 200.;

impl Default for CellDock {
    fn default() -> Self {
        Self {
            open: false,
            details: false,
            height: HEIGHT,
            drag: None,
            drafts: HashMap::new(),
            edits: HashMap::new(),
            isolated: Vec::new(),
            shown: None,
            resume: None,
            buffer: None,
            editing: false,
            hex: false,
            wrap: true,
            original: false,
            ask: None,
            message: String::new(),
        }
    }
}

fn hex_text(value: &str) -> String {
    let mut out = String::new();
    for (i, row) in value.as_bytes().chunks(16).enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let _ = write!(out, "{:08X}   ", i * 16);
        for (j, b) in row.iter().enumerate() {
            if j == 8 {
                out.push(' ');
            }
            let _ = write!(out, "{b:02X} ");
        }
    }
    out
}

fn validate(kind: Kind, source: Option<&Value>, value: &str) -> Result<(), &'static str> {
    if value.len() > 1024 * 1024 {
        return Err("编辑值不能超过 1 MiB。");
    }
    if source.is_some_and(|v| v.is_array() || v.is_object()) {
        let parsed =
            searchdbpad_transport::parse_input(value).map_err(|_| "请填写有效的 JSON。")?;
        if !(parsed.is_array() || parsed.is_object()) {
            return Err("请填写 JSON 对象或数组。");
        }
        return Ok(());
    }
    match kind {
        Kind::Number => {
            number(value)?;
        }
        Kind::Boolean if !matches!(value, "true" | "false") => {
            return Err("请选择 true 或 false。");
        }
        Kind::Date => {
            in_zone(value, &jiff::tz::TimeZone::system())?;
        }
        _ => {}
    }
    Ok(())
}

impl CellDock {
    pub(crate) fn close_panels(&mut self) {
        self.open = false;
        self.details = false;
        self.clear_selection();
    }
    pub(crate) fn break_chain(&mut self) {
        self.resume = None;
        self.close_panels();
    }
    /// A revoked session can no longer match these keys. Preserve the
    /// unsaved state for close/reconnect confirmation, not for new results.
    pub(crate) fn isolate(&mut self) {
        for map in [&mut self.drafts, &mut self.edits] {
            if !map.is_empty() {
                self.isolated.push(std::mem::take(map));
            }
        }
    }

    fn restore_cursor(&mut self, grid: &mut Grid) {
        let Some((key, whole)) = self.resume.take() else {
            return;
        };
        let payload = grid.payload();
        if key.anonymous.is_some()
            || payload["connectionId"].as_str().unwrap_or_default() != key.connection
            || payload["resourceName"].as_str().unwrap_or_default() != key.resource
        {
            return;
        }
        let row = payload["hits"].as_array().and_then(|rows| {
            rows.iter().enumerate().position(|(i, hit)| {
                grid.cell_text(i, "_id") == key.id
                    && hit["index"].as_str().unwrap_or_default() == key.index
            })
        });
        if let Some(index) = row
            && grid.unique_id(index)
            && grid.cell(index, &key.field).is_some()
        {
            grid.select(index, Some(&key.field));
            if whole {
                grid.select(index, None);
            }
        }
    }
    pub(crate) fn has_changes(&self) -> bool {
        !self.drafts.is_empty() || !self.edits.is_empty() || !self.isolated.is_empty()
    }
    pub(crate) fn clear_selection(&mut self) {
        self.shown = None;
        self.ask = None;
        self.buffer = None;
        self.editing = false;
        self.drag = None;
        self.message.clear();
    }
    pub(super) fn composing(&self, cx: &App) -> bool {
        self.open
            && match self.buffer.as_ref() {
                Some(Buffer::Text(v)) => v.read(cx).is_composing(),
                Some(Buffer::Input(v)) => v.read(cx).is_composing(),
                _ => false,
            }
    }
    pub(crate) fn mark(&self, grid: &Grid, index: usize, field: &str) -> Option<bool> {
        if !self.has_changes() || grid.incomplete() || grid.cell(index, field).is_none() {
            return None;
        }
        let key = Key::new(grid, index, field);
        if self.edits.contains_key(&key) {
            Some(true)
        } else {
            self.drafts.contains_key(&key).then_some(false)
        }
    }
}

impl QueryTab {
    pub(crate) fn start_grid_request(&mut self) {
        // Reuse only the same record on this connection. Never carry an
        // anonymous selection over by its old visual position.
        if self.state == Status::Success {
            self.cells.resume = self
                .grid
                .selection
                .as_ref()
                .map(|s| (Key::new(&self.grid, s.index, &s.key), s.whole));
        } else if self.state == Status::Idle {
            // A manually edited query starts a different recovery chain.
            self.cells.break_chain();
        }
        self.reset();
    }
    pub(crate) fn finish_grid_request(&mut self) {
        self.cells.restore_cursor(&mut self.grid);
        if self.grid.selection.is_none() {
            self.cells.close_panels();
            return;
        }
        if self.cells.open || self.cells.details {
            self.restore_panels();
        } else {
            self.grid.reveal_selection();
        }
    }
    fn cell_original(&self) -> String {
        let Some(s) = &self.grid.selection else {
            return String::new();
        };
        let raw = self.grid.cell_text(s.index, &s.key);
        if self.cells.editing {
            if self.grid.cell(s.index, &s.key).is_none_or(Value::is_null) {
                return String::new();
            }
            if self.kind(&s.key) == Kind::Date
                && let Ok(dt) = local_date(&raw)
            {
                return dates::stamp(dt);
            }
        }
        raw
    }
    fn cell_source(&self) -> Option<&Value> {
        let selection = self.grid.selection.as_ref()?;
        self.grid.cell(selection.index, &selection.key)
    }
    fn editable(&self) -> bool {
        self.state == Status::Success
            && self.grid.table_available()
            && self
                .grid
                .selection
                .as_ref()
                .is_some_and(|s| !matches!(s.key.as_str(), "_id" | "_index"))
            && self.cell_source().is_some()
    }
}

impl Workbench {
    pub(crate) fn show_cell(&mut self, open: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx)
            || self.confirm.is_some()
            || self.tab().state != Status::Success
            || !self.tab().grid.table_available()
        {
            return;
        }
        let tab = self.tab_mut();
        tab.cells.open = open;
        if open {
            tab.restore_panels();
        } else {
            tab.cells.clear_selection();
        }
        tab.grid_focus.focus(w, cx);
        self.sync_cell(w, cx);
        cx.notify();
    }

    pub(crate) fn sync_cell(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let tab = self.tab();
        if tab.state != Status::Success
            || !tab.cells.open
            || !tab.grid.table_available()
            || self.home
            || self.active().form
        {
            return;
        }
        let Some(selection) = tab.grid.selection.as_ref() else {
            return;
        };
        let key = Key::new(&tab.grid, selection.index, &selection.key);
        if tab.cells.shown.as_ref() == Some(&key) && tab.cells.buffer.is_some() {
            return;
        }
        if tab.cells.shown.as_ref() != Some(&key) {
            let d = &mut self.tab_mut().cells;
            d.original = false;
            d.editing = d.edits.contains_key(&key);
            d.ask = None;
            d.message.clear();
        }
        let tab = self.tab();
        let d = &tab.cells;
        let kind = tab.kind(&key.field);
        let mut value = if !d.original
            && let Some(v) = d.edits.get(&key).or_else(|| d.drafts.get(&key))
        {
            v.clone()
        } else {
            tab.cell_original()
        };
        let error = if d.editing {
            validate(kind, tab.cell_source(), &value).err()
        } else {
            None
        };
        let inline = d.editing
            && matches!(
                kind,
                Kind::Date | Kind::Number | Kind::Boolean | Kind::Keyword
            )
            && !value.contains(['\r', '\n'])
            && !tab
                .cell_source()
                .is_some_and(|v| v.is_object() || v.is_array());
        let buffer = if inline {
            let input = cx.new(|cx| InputState::new(w, cx).default_value(value));
            cx.subscribe(&input, |s, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && matches!(&s.tab().cells.buffer,Some(Buffer::Input(v)) if *v==field)
                {
                    s.cell_change(cx);
                }
            })
            .detach();
            Buffer::Input(input)
        } else {
            let hex = d.hex && !d.editing;
            if hex {
                value = hex_text(&value);
            }
            let field = cx.new(|cx| {
                EditorState::new(w, cx)
                    .line_number(false)
                    .soft_wrap(!hex && d.wrap)
                    .default_value(value)
            });
            cx.subscribe(&field, |s, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && matches!(&s.tab().cells.buffer,Some(Buffer::Text(v)) if *v==field)
                {
                    s.cell_change(cx);
                }
            })
            .detach();
            Buffer::Text(field)
        };
        let d = &mut self.tab_mut().cells;
        d.message = error.unwrap_or_default().to_owned();
        d.shown = Some(key);
        d.buffer = Some(buffer);
    }

    pub(crate) fn open_selected_cell(
        &mut self,
        edit: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if edit && self.tab().editable() {
            self.edit_cell(w, cx);
            return;
        }
        self.show_cell(true, w, cx);
        if let Some(buf) = &self.tab().cells.buffer {
            buf.focus(cx).focus(w, cx);
        }
    }

    pub(crate) fn edit_cell(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.tab().editable() || self.composing(w, cx) {
            return;
        }
        self.show_cell(true, w, cx);
        let d = &mut self.tab_mut().cells;
        d.editing = true;
        d.original = false;
        d.hex = false;
        d.buffer = None;
        d.message.clear();
        self.sync_cell(w, cx);
        if let Some(buf) = &self.tab().cells.buffer {
            buf.focus(cx).focus(w, cx);
            if let Buffer::Input(v) = buf {
                v.update(cx, |e, cx| e.set_selected_range(0..e.value().len(), cx));
            }
        }
        cx.notify();
    }

    pub(crate) fn cell_change(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab();
        if !tab.cells.editing || !tab.editable() {
            return;
        }
        let (Some(key), Some(buf)) = (tab.cells.shown.clone(), &tab.cells.buffer) else {
            return;
        };
        let value = buf.value(cx).to_string();
        let original = tab.cell_original();
        let changed = tab.cells.drafts.get(&key).unwrap_or(&original) != &value;
        let error = validate(tab.kind(&key.field), tab.cell_source(), &value).err();
        let d = &mut self.tab_mut().cells;
        d.message = error.unwrap_or("").to_owned();
        if changed {
            d.edits.insert(key, value);
        } else {
            d.edits.remove(&key);
        }
        cx.notify();
    }

    fn finish_cell(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || !self.tab().editable() {
            return;
        }
        let Some(key) = self.tab().cells.shown.clone() else {
            return;
        };
        let original = self.tab().cell_original();
        if save && (!self.tab().cells.editing || self.tab().cells.ask.is_some()) {
            return;
        }
        let d = &mut self.tab_mut().cells;
        if save {
            if !d.message.is_empty() {
                return;
            }
            let Some(value) = d.edits.remove(&key) else {
                return;
            };
            if value == original {
                d.drafts.remove(&key);
            } else {
                d.drafts.insert(key, value);
            }
            self.shelf.note = "单元格副本仅保留在此标签页，表格仍显示原值。".into();
        } else {
            match d.ask {
                Some(Ask::Delete) => {
                    d.drafts.remove(&key);
                }
                Some(Ask::Discard) => {
                    d.edits.remove(&key);
                }
                None if d.edits.contains_key(&key) => {
                    d.ask = Some(Ask::Discard);
                    cx.notify();
                    return;
                }
                None => {}
            }
        }
        let d = &mut self.tab_mut().cells;
        d.ask = None;
        d.editing = false;
        d.original = false;
        d.buffer = None;
        d.message.clear();
        self.tab().grid_focus.focus(w, cx);
        self.sync_cell(w, cx);
        cx.notify();
    }

    pub(super) fn cell_key(
        &mut self,
        ev: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let tab = self.tab();
        if !tab.cells.open
            || tab.state != Status::Success
            || !tab.grid.table_available()
            || self.home
            || self.active().form
            || self.confirm.is_some()
        {
            return false;
        }
        let focused = tab
            .cells
            .buffer
            .as_ref()
            .is_some_and(|b| b.focus(cx).is_focused(w));
        if !(focused || tab.grid_focus.is_focused(w)) {
            return false;
        }
        let key = &ev.keystroke;
        match key.key.as_str() {
            "s" if key.modifiers.control && tab.cells.editing => self.finish_cell(true, w, cx),
            "s" | "enter" if key.modifiers.control && focused => {}
            "escape" if tab.cells.ask.is_some() => {
                self.tab_mut().cells.ask = None;
                cx.notify();
            }
            "escape" if tab.cells.editing => self.finish_cell(false, w, cx),
            "escape" if focused => self.show_cell(false, w, cx),
            "escape"
                if tab.grid_focus.is_focused(w)
                    && tab.pending.is_none()
                    && self.active().handshake.is_none() =>
            {
                self.show_cell(false, w, cx)
            }
            "f2" if focused => self.edit_cell(w, cx),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{CellDock, Grid, Key, Kind, hex_text, validate};
    use serde_json::json;
    #[test]
    fn hex_is_utf8_and_validation_never_coerces_typed_drafts() {
        assert_eq!(hex_text("A中"), "00000000   41 E4 B8 AD ");
        assert!(validate(Kind::Boolean, None, "true").is_ok());
        assert!(validate(Kind::Boolean, None, "1").is_err());
        assert!(validate(Kind::Number, None, "12.3").is_ok());
        assert!(validate(Kind::Number, None, "12x").is_err());
        assert!(validate(Kind::Date, None, "2026-02-30 00:00:00").is_err());
    }
    #[test]
    fn sorting_or_refresh_follows_the_same_hit_only() {
        let mut grid = Grid::default();
        let mut page = json!({"resourceName":"orders","connectionId":"live","hits":[
            {"id":"1","fields":{"status":"paid"}},{"id":"2","fields":{"status":"failed"}}]});
        grid.set_response(page.clone(), String::new());
        let key = Key::new(&grid, 1, "status");
        let mut dock = CellDock {
            resume: Some((key.clone(), true)),
            ..Default::default()
        };
        page["hits"].as_array_mut().unwrap().reverse();
        grid.set_response(page.clone(), String::new());
        dock.restore_cursor(&mut grid);
        let cursor = grid.selection.as_ref().unwrap();
        assert_eq!(cursor.index, 0);
        assert_eq!(cursor.key, "status");
        assert!(cursor.whole);
        dock.resume = Some((key, false));
        page["connectionId"] = "other".into();
        grid.set_response(page, String::new());
        dock.restore_cursor(&mut grid);
        assert!(grid.selection.is_none());
    }

    #[test]
    fn ambiguous_ids_and_missing_fields_never_resurrect_a_selection_or_copy() {
        let mut grid = Grid::default();
        let mut page = json!({"connectionId":"c","resourceName":"orders","requestSeq":1,"hits":[
            {"id":"1","index":"a","fields":{"status":"failed"}}]});
        grid.set_response(page.clone(), String::new());
        let key = Key::new(&grid, 0, "status");
        let mut dock = CellDock::default();
        dock.edits.insert(key.clone(), "local".into());
        for hits in [
            json!([{"id":"1","index":"a","fields":{"status":"failed"}},{"id":"1","index":"a","fields":{"status":"paid"}}]),
            json!([{"id":"1","index":"a","fields":{}}]),
            json!([{"index":"a","fields":{"status":"failed"}}]),
            json!([{"index":"b","id":"1","fields":{"status":"failed"}}]),
        ] {
            dock.resume = Some((key.clone(), false));
            page["hits"] = hits;
            page["requestSeq"] = 2.into();
            grid.set_response(page.clone(), String::new());
            dock.restore_cursor(&mut grid);
            assert!(grid.selection.is_none() && dock.resume.is_none());
            assert_eq!(dock.mark(&grid, 0, "status"), None);
        }
        page["hits"][0]["index"] = "a".into();
        grid.set_response(page, String::new());
        dock.restore_cursor(&mut grid);
        assert!(grid.selection.is_none());
        assert_eq!(dock.mark(&grid, 0, "status"), Some(true));
        dock.isolate();
        assert!(dock.has_changes());
        assert_eq!(dock.mark(&grid, 0, "status"), None);
    }

    #[test]
    fn local_copies_do_not_mutate_results_or_follow_ids_across_indices() {
        let mut grid = Grid::default();
        let payload = json!({"resourceName":"orders-*","hits":[
            {"index":"first","id":"42","fields":{"amount":55}},
            {"index":"second","id":"42","fields":{"amount":61}}]});
        grid.set_response(payload.clone(), String::new());
        let mut dock = CellDock::default();
        dock.drafts
            .insert(Key::new(&grid, 0, "amount"), "10".into());
        assert_eq!(dock.mark(&grid, 0, "amount"), Some(false));
        assert_eq!(dock.mark(&grid, 1, "amount"), None);
        assert_eq!(dock.mark(&grid, 0, "other"), None);
        assert_eq!(grid.payload(), &payload);
        let mut other = payload.clone();
        other["connectionId"] = "second".into();
        grid.set_response(other, String::new());
        assert_eq!(dock.mark(&grid, 0, "amount"), None);
        assert!(!CellDock::default().has_changes());
    }
}
