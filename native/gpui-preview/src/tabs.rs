//! A query tab owns the editor entities (including undo history), view and
//! request state. IDs never depend on display order or get reused on close.
use super::*;

pub(super) struct QueryTab {
    pub browse: Option<view::Browse>,
    pub favorites: bool,
    pub id: usize,
    pub target: String,
    pub title: String,
    pub pinned: Option<Sample>,
    pub condition: Option<studio::FormDraft>,
    pub generated: Option<SharedString>,
    pub sample_time: Option<String>,
    pub schema_job: Option<tokio::task::AbortHandle>,
    pub schema_generation: u64,
    pub schema: Arc<Value>,
    pub schema_error: String,
    pub filter: Entity<InputState>,
    pub editor: Entity<EditorState>,
    alternate: Option<Entity<EditorState>>,
    pub pending: Option<Active>,
    pub state: Status,
    pub failure: Option<QueryFailure>,
    pub show_error_code: bool,
    pub preview_count: Option<u32>,
    pub copied_request: bool,
    pub elapsed: u128,
    pub grid: grid::Grid,
    pub grid_focus: FocusHandle,
    pub detail_focus: FocusHandle,
    pub cells: view::CellDock,
    focus: TabFocus,
    pub drawer: bool,
}

#[derive(Clone, Copy)]
enum TabFocus {
    Editor,
    Filter,
    Catalog,
    Alias,
    Address,
    Username,
    Password,
}

fn new_editor(solr: bool, w: &mut Window, cx: &mut Context<Workbench>) -> Entity<EditorState> {
    let editor = cx.new(|cx| {
        EditorState::new(w, cx)
            .language("json")
            .line_number(true)
            .soft_wrap(false)
            .default_value(if solr { SOLR } else { DSL })
    });
    cx.subscribe(&editor, |s, source, ev: &InputEvent, cx| {
        if !matches!(ev, InputEvent::Change) {
            return;
        }
        for w in &mut s.spaces {
            if let Some(tab) = w.tabs.iter_mut().find(|t| t.editor == source) {
                if tab.pending.is_none() {
                    tab.reset();
                }
                let owner = w.id;
                s.edited(owner, cx);
                cx.notify();
                break;
            }
        }
    })
    .detach();
    editor
}

impl QueryTab {
    pub fn new(id: usize, solr: bool, w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let filter = input("", "搜索字段名或类型", w, cx);
        cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        Self {
            id,
            browse: None,
            favorites: false,
            target: String::new(),
            title: String::new(),
            pinned: None,
            condition: None,
            generated: None,
            sample_time: None,
            schema_job: None,
            schema_generation: 0,
            schema: Arc::new(Value::Null),
            schema_error: String::new(),
            filter,
            editor: new_editor(solr, w, cx),
            alternate: None,
            pending: None,
            state: Status::Idle,
            failure: None,
            show_error_code: false,
            preview_count: None,
            copied_request: false,
            elapsed: 0,
            grid: grid::Grid::default(),
            grid_focus: cx.focus_handle(),
            detail_focus: cx.focus_handle(),
            cells: Default::default(),
            focus: TabFocus::Editor,
            drawer: false,
        }
    }
    pub fn reset(&mut self) {
        self.preview_count = None;
        self.copied_request = false;
        self.failure = None;
        self.show_error_code = false;
        self.grid.clear_result();
        self.cells.clear_selection();
        self.state = Status::Idle;
        self.elapsed = 0;
        self.sample_time = None;
    }
    pub fn bind(&mut self, target: String, generation: u64, w: &mut Window, cx: &mut App) {
        self.reset();
        self.cells.break_chain();
        self.pinned = None;
        if let Some(b) = &mut self.browse {
            b.forget();
        }
        // A saved tab keeps an unsent form when the same resource reconnects.
        if self.target != target {
            self.condition = None;
        }
        if let Some(job) = self.schema_job.take() {
            job.abort();
        }
        if self.target != target {
            self.grid = grid::Grid::default();
        }
        self.target = target;
        self.schema_generation = generation;
        self.schema = Arc::new(Value::Null);
        self.schema_error.clear();
        self.filter.update(cx, |e, cx| e.set_value("", w, cx));
        self.drawer = false;
        self.focus = TabFocus::Editor;
    }
    pub fn change_language(&mut self, solr: bool, w: &mut Window, cx: &mut Context<Workbench>) {
        self.condition = None;
        self.generated = None;
        let next = self
            .alternate
            .take()
            .unwrap_or_else(|| new_editor(solr, w, cx));
        self.alternate = Some(std::mem::replace(&mut self.editor, next));
    }
    pub(crate) fn pending_filters(&self, cx: &App) -> bool {
        self.browse.as_ref().is_some_and(|b| b.dirty(self, cx))
    }
    fn modified(&self, solr: bool, cx: &App) -> bool {
        self.cells.has_changes()
            || self.pending_filters(cx)
            || self.content_changed(solr, cx)
            || self.alternate_changed(solr, cx)
            || self.pending_condition(cx).is_some()
    }
    pub(super) fn content_changed(&self, solr: bool, cx: &App) -> bool {
        self.browse.is_none()
            && self.editor.read(cx).value().as_ref() != if solr { SOLR } else { DSL }
    }
    pub(super) fn alternate_changed(&self, solr: bool, cx: &App) -> bool {
        let other = if solr { DSL } else { SOLR };
        self.alternate
            .as_ref()
            .is_some_and(|a| a.read(cx).value().as_ref() != other)
    }
    pub fn displayed(&self) -> &Entity<EditorState> {
        self.pending
            .as_ref()
            .and_then(|p| p.snapshot.as_ref())
            .unwrap_or(&self.editor)
    }

    pub(crate) fn blocked(&self) -> bool {
        self.failure.is_some_and(|f| f.invalidated)
    }

    pub(crate) fn current_document(&self) -> Option<(&Value, String)> {
        if self.state != Status::Success || self.pending.is_some() {
            return None;
        }
        self.grid.inspected_record()
    }

    pub(crate) fn invalidate_read(
        &mut self,
        failure: QueryFailure,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let dirty = self.pending_filters(cx);
        self.reset();
        self.failure = Some(failure);
        self.state = Status::Error(failure.message.into());
        self.pinned = None;
        self.cells.break_chain();
        self.cells.isolate();
        if let Some(job) = self.schema_job.take() {
            job.abort();
        }
        self.schema = Arc::new(Value::Null);
        self.schema_error.clear();
        if let Some(b) = &mut self.browse {
            b.revoke(dirty, w, cx);
            self.editor.update(cx, |e, cx| e.set_value("", w, cx));
        }
    }
}

impl Drop for QueryTab {
    fn drop(&mut self) {
        if let Some(job) = self.schema_job.take() {
            job.abort();
        }
        if let Some(job) = self.pending.take() {
            job.abort.abort();
        }
    }
}

pub(super) fn neighbor(index: usize, len: usize, reverse: bool) -> usize {
    if reverse {
        (index + len - 1) % len
    } else {
        (index + 1) % len
    }
}

fn after_close(index: usize, removed: usize, remaining: usize) -> usize {
    (index - usize::from(removed < index)).min(remaining.saturating_sub(1))
}

impl Workbench {
    pub(super) fn tab(&self) -> &QueryTab {
        &self.active().tabs[self.active().current]
    }
    pub(super) fn tab_mut(&mut self) -> &mut QueryTab {
        let space = self.active_mut();
        &mut space.tabs[space.current]
    }
    pub(super) fn running(&self) -> Option<usize> {
        self.active().running()
    }
    pub(super) fn remember_focus(&mut self, w: &Window, cx: &App) {
        self.tab_mut().focus = if self.tab().filter.focus_handle(cx).is_focused(w) {
            TabFocus::Filter
        } else if self.active().alias.focus_handle(cx).is_focused(w) {
            TabFocus::Alias
        } else if self.active().url.focus_handle(cx).is_focused(w) {
            TabFocus::Address
        } else if self.active().user.focus_handle(cx).is_focused(w) {
            TabFocus::Username
        } else if self.active().password.focus_handle(cx).is_focused(w) {
            TabFocus::Password
        } else if self.active().search.focus_handle(cx).is_focused(w) {
            TabFocus::Catalog
        } else {
            TabFocus::Editor
        };
    }
    pub(super) fn restore_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let space = self.active();
        let form = space.form && space.handshake.is_none();
        if !form && self.tab().favorites {
            self.tab().filter.update(cx, |e, cx| e.focus(w, cx));
            return;
        }
        if !form && self.tab().browse.is_some() {
            if space.hide_left || self.tab().grid.selection.is_some() {
                self.tab().grid_focus.focus(w, cx);
            } else {
                space.search.update(cx, |e, cx| e.focus(w, cx));
            }
            return;
        }
        match self.tab().focus {
            TabFocus::Alias if form => space.alias.update(cx, |e, cx| e.focus(w, cx)),
            TabFocus::Address if form => space.url.update(cx, |e, cx| e.focus(w, cx)),
            TabFocus::Username if form && space.basic => {
                space.user.update(cx, |e, cx| e.focus(w, cx))
            }
            TabFocus::Password if form && space.basic => {
                space.password.update(cx, |e, cx| e.focus(w, cx))
            }
            TabFocus::Filter => self.fields_panel(true, w, cx),
            TabFocus::Catalog if !space.form && !space.hide_left => {
                space.search.update(cx, |e, cx| e.focus(w, cx))
            }
            _ => self.tab().displayed().update(cx, |e, cx| e.focus(w, cx)),
        }
    }
    pub(super) fn activate(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        let Some(index) = self.active().tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.home = false;
        self.choices = None;
        self.calendar = None;
        self.confirm = None;
        self.remember_focus(w, cx);
        self.active_mut().current = index;
        self.edited(self.active().id, cx);
        self.restore_focus(w, cx);
        cx.notify();
    }
    pub(super) fn cycle(&mut self, reverse: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.activate(
            self.active().tabs[neighbor(self.active().current, self.active().tabs.len(), reverse)]
                .id,
            w,
            cx,
        )
    }
    pub(super) fn add_tab(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        self.next_id += 1;
        let mut tab = QueryTab::new(self.next_id, self.active().engine == 2, w, cx);
        let source = self.tab();
        tab.target = source.target.clone();
        tab.schema = source.schema.clone();
        tab.schema_error = source.schema_error.clone();
        let reload = !tab.target.is_empty() && tab.schema.is_null() && tab.schema_error.is_empty();
        self.active_mut().tabs.push(tab);
        self.activate(self.next_id, w, cx);
        if reload {
            self.select(self.tab().target.clone(), w, cx);
        }
    }
    pub(super) fn ask_close(&mut self, what: Close, w: &mut Window, cx: &mut Context<Self>) {
        if self.confirm.is_some() {
            return;
        }
        self.before_close = w.focused(cx);
        self.confirm = Some(what);
        self.keep_focus.focus(w, cx);
        cx.notify();
    }
    pub(super) fn keep_open(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.confirm = None;
        if let Some(previous) = self.before_close.take() {
            previous.focus(w, cx);
        } else if !self.home && self.tab().grid.table_available() {
            self.tab().grid_focus.focus(w, cx);
        } else {
            self.restore_focus(w, cx);
        }
        cx.notify();
    }
    pub(super) fn request_close(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx)
            || self.active().closing.is_some()
            || self.confirm == Some(Close::Connection)
        {
            return;
        }
        let Some(tab) = self.active().tabs.iter().find(|t| t.id == id) else {
            return;
        };
        if tab.pending.is_some() || tab.modified(self.active().engine == 2, cx) {
            self.ask_close(Close::Tab(id), w, cx);
        } else {
            self.remove_tab(self.selected, id, w, cx);
        }
    }
    pub(super) fn confirm_close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        let Some(Close::Tab(id)) = self.confirm else {
            return;
        };
        self.confirm = None;
        if self.running() == Some(id) {
            self.active_mut().closing = Some(id);
            self.stop_tab(id, w, cx);
            cx.notify();
        } else {
            self.remove_tab(self.selected, id, w, cx);
        }
    }
    pub(super) fn remove_tab(
        &mut self,
        space_index: usize,
        id: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let space = &mut self.spaces[space_index];
        let Some(index) = space
            .tabs
            .iter()
            .position(|t| t.id == id && t.pending.is_none())
        else {
            return;
        };
        if self.confirm == Some(Close::Tab(id)) {
            self.confirm = None;
        }
        space.tabs.remove(index);
        if space.tabs.is_empty() {
            self.next_id += 1;
            space
                .tabs
                .push(QueryTab::new(self.next_id, space.engine == 2, w, cx));
        }
        let restore = space.current == index && self.selected == space_index;
        space.current = after_close(space.current, index, space.tabs.len());
        let space_id = space.id;
        self.edited(space_id, cx);
        if restore {
            self.restore_focus(w, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{after_close, neighbor};
    #[test]
    fn close_preserves_identity_or_prefers_the_right_neighbor() {
        assert_eq!(after_close(2, 0, 3), 1);
        assert_eq!(after_close(1, 2, 3), 1);
        assert_eq!(after_close(1, 1, 3), 1);
        assert_eq!(after_close(3, 3, 3), 2);
        assert_eq!(after_close(0, 0, 1), 0);
    }
    #[test]
    fn cycling_wraps_at_both_ends() {
        assert_eq!(neighbor(0, 1, true), 0);
        assert_eq!(neighbor(0, 3, true), 2);
        assert_eq!(neighbor(2, 3, false), 0);
    }
}
