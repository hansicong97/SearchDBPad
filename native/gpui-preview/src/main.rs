#![windows_subsystem = "windows"]
#![forbid(unsafe_code)]
mod address;
mod choices;
#[cfg(feature = "probe")]
mod composition;
use address::FormMode;
use choices::{Choice, Trigger};
mod connections;
mod editor;
mod exit;
mod filters;
mod grid;
mod library;
mod studio;
use searchdbpad_desktop::{
    query::Sample,
    store::{Address, Outcome},
};
use studio::{Page, Panel};
mod menu;
mod model;
#[cfg(feature = "probe")]
mod probe;
mod tabs;
mod view;
use tabs::QueryTab;

use gpui::{prelude::*, *};
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{EditorState, InputEvent, InputState},
};
use model::*;
use searchdbpad_transport::{Reply, SearchResponse, Session};
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};
use view::{Layout, Palette};

#[derive(PartialEq)]
enum Status {
    Idle,
    Running,
    Success,
    Partial,
    Cancelled,
    Error(String),
}
struct Active {
    record: Option<String>,
    submitted_at: Instant,
    sequence: u64,
    message: String,
    abort: tokio::task::AbortHandle,
    // A stopped request can finish on the next frame before the UI sees
    // its JoinHandle. Retain only a confirmed access failure, never data.
    invalidation: Arc<std::sync::OnceLock<QueryFailure>>,
    start: Instant,
    stopped: bool,
    snapshot: Option<Entity<EditorState>>,
    #[cfg(feature = "probe")]
    finished: Arc<std::sync::OnceLock<Instant>>,
    #[cfg(feature = "probe")]
    snapshot_at_stop: bool,
}

#[derive(PartialEq, Clone, Copy)]
enum Completion {
    Join,
    BeforeDraw,
}

impl Active {
    // Both callbacks run on the UI thread. Only one can consume this request.
    // A delayed join or frame callback must leave any newer query alone.
    fn take_completed(slot: &mut Option<Self>, sequence: u64, via: Completion) -> Option<Self> {
        slot.take_if(|p| {
            p.sequence == sequence
                && (via == Completion::Join || (p.stopped && p.abort.is_finished()))
        })
    }
}

fn style_fonts(ui: &'static str, mono: &'static str, cx: &mut App) {
    let theme = Theme::global_mut(cx);
    theme.font_family = ui.into();
    theme.mono_font_family = mono.into();
    theme.mono_font_size = px(14.);
    theme.focus_ring = true;
    theme.ring = rgb(0x5784e0).into();
}
fn preferred(cx: &App, name: &'static str, fallback: &'static str) -> &'static str {
    if cx.text_system().all_font_names().iter().any(|n| n == name) {
        name
    } else {
        fallback
    }
}
struct Workbench {
    choices: Option<choices::Choices>,
    calendar: Option<view::Dates>,
    collapsed_groups: std::collections::HashSet<String>,
    display: view::DisplaySettings,
    sheet: bool,
    home: bool,
    home_open: bool,
    ui_font: &'static str,
    mono: &'static str,
    metric: &'static str,
    runtime: tokio::runtime::Runtime,
    spaces: Vec<Workspace>,
    selected: usize,
    next_space: usize,
    next_id: usize,
    confirm: Option<Close>,
    keep_focus: FocusHandle,
    sidebar_focus: FocusHandle,
    before_close: Option<FocusHandle>,
    exit: Option<exit::ExitPrompt>,
    layout: Layout,
    file_menu: Entity<gpui_component::menu::AppMenuBar>,
    shelf: library::Shelf,
    panel: Option<Panel>,
    #[cfg(feature = "probe")]
    probe: Option<probe::Probe>,
}

#[derive(Clone, Copy, PartialEq)]
enum Close {
    Tab(usize),
    Connection,
    Reset(usize),
}

struct Workspace {
    id: usize,
    session: Arc<Session>,
    writable: bool,
    profile: Option<String>,
    dirty: bool,
    draft_session: searchdbpad_desktop::store::DraftSession,
    draft_warning: String,
    endpoint_at_connect: Option<Address>,
    authority: Option<searchdbpad_desktop::authority::Authority>,
    last_task: String,
    tasks: studio::TaskList,
    transfer: Option<Box<Panel>>,
    engine: usize,
    generation: u64,
    connection: Value,
    read_revoked: bool,
    host: String,
    alias: Entity<InputState>,
    url: Entity<InputState>,
    port: Entity<InputState>,
    path: Entity<InputState>,
    path_visible: bool,
    https: bool,
    form_mode: FormMode,
    remember_password: bool,
    user: Entity<InputState>,
    password: Entity<InputState>,
    basic: bool,
    form: bool,
    hide_left: bool,
    hide_right: bool,
    collapsed: bool,
    handshake: Option<tokio::task::AbortHandle>,
    form_folder: Option<String>,
    expanded_name: Option<String>,
    testing: bool,
    test_message: String,
    error: String,
    catalog: Vec<String>,
    search: Entity<InputState>,
    tabs: Vec<QueryTab>,
    current: usize,
    closing: Option<usize>,
    sequence: u64,
}

fn input(
    value: &'static str,
    hint: &'static str,
    w: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(w, cx)
            .default_value(value)
            .placeholder(hint)
    })
}
impl Workbench {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let shelf = library::Shelf::new();
        let sizes = shelf.store.read().geometry.normalized();
        let first = Workspace::new(1, 1, sizes, w, cx);
        let sidebar_focus = cx.focus_handle();
        if cfg!(feature = "probe") {
            first.tabs[0].editor.update(cx, |e, cx| e.focus(w, cx));
        } else if first.hide_left {
            sidebar_focus.focus(w, cx);
        } else {
            first.search.update(cx, |e, cx| e.focus(w, cx));
        }
        cx.observe_window_appearance(w, |s, w, cx| {
            if s.layout.theme == 0 {
                s.theme(0, w, cx)
            }
        })
        .detach();
        let theme = shelf.store.read().theme as usize;
        Theme::change(
            match theme {
                1 => ThemeMode::Light,
                2 => ThemeMode::Dark,
                _ => w.appearance().into(),
            },
            Some(w),
            cx,
        );
        let view = cx.weak_entity();
        w.on_window_should_close(cx, move |w, cx| {
            view.update(cx, |s, cx| s.request_exit(w, cx))
                .unwrap_or(true)
        });
        let ui = preferred(cx, "Noto Sans SC", "Microsoft YaHei UI");
        let mono = preferred(cx, "IBM Plex Mono", "Consolas");
        style_fonts(ui, mono, cx);
        let layout = Layout::from_geometry(sizes, theme);
        Self {
            choices: None,
            calendar: None,
            collapsed_groups: Default::default(),
            display: shelf.store.read().display,
            sheet: false,
            home: !cfg!(feature = "probe"),
            home_open: true,
            ui_font: ui,
            mono,
            metric: preferred(cx, "Noto Sans", "Segoe UI"),
            runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("runtime"),
            spaces: vec![first],
            selected: 0,
            next_space: 1,
            next_id: 1,
            confirm: None,
            keep_focus: cx.focus_handle(),
            sidebar_focus,
            before_close: None,
            exit: None,
            layout,
            file_menu: gpui_component::menu::AppMenuBar::new(cx),
            shelf,
            panel: None,
            #[cfg(feature = "probe")]
            probe: probe::Probe::open(w, cx),
        }
    }
    #[cfg(feature = "probe")]
    fn switch_engine(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.pick_engine((self.active().engine + 1) % 3, w, cx)
    }
    fn pick_engine(&mut self, engine: usize, w: &mut Window, cx: &mut Context<Self>) {
        if engine == self.active().engine {
            return;
        }
        if !self.can_connect(w, cx) || self.active().engine_bound() {
            return;
        }
        let restore = self.tab().editor.focus_handle(cx).is_focused(w)
            || self.tab().filter.focus_handle(cx).is_focused(w);
        self.collect_drafts(cx);
        let space = self.active_mut();
        space.profile = None;
        space.dirty = false;
        space.authority = None;
        let was_solr = space.engine == 2;
        space.engine = engine;
        space.clear_password(w, cx);
        if was_solr != (space.engine == 2) {
            for tab in &mut space.tabs {
                tab.change_language(space.engine == 2, w, cx);
            }
            let path = space.path.read(cx).value();
            if space.engine == 2 && path.is_empty() {
                space.path.update(cx, |e, cx| e.set_value("/solr", w, cx));
                space.path_visible = true;
            } else if was_solr && path == "/solr" {
                space.path.update(cx, |e, cx| e.set_value("", w, cx));
                space.path_visible = false;
            }
        }
        space.invalidate_connection(w, cx);
        if restore {
            self.tab().editor.update(cx, |e, cx| e.focus(w, cx));
        }
        cx.notify()
    }
    fn complete<T: Send + 'static>(
        &self,
        job: tokio::task::JoinHandle<Result<T, Value>>,
        w: &Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Result<T, Value>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        cx.spawn_in(w, async move |this, cx| {
            let reply = job.await.unwrap_or(Err(Value::Null));
            let _ = this.update_in(cx, |s, w, cx| {
                done(s, reply, w, cx);
            });
        })
        .detach();
    }
    fn select(&mut self, target: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.active().handshake.is_some()
            || self.confirm.is_some()
            || self.tab().pending.is_some()
            || self.composing(w, cx)
            || !self.active().can_read_target(&target)
        {
            return;
        }
        self.active_mut().generation += 1;
        let generation = self.active().generation;
        let owner = self.tab().id;
        self.tab_mut().bind(target.clone(), generation, w, cx);
        self.tab().editor.update(cx, |e, cx| e.focus(w, cx));
        self.edited(self.active().id, cx);
        self.load_schema(owner, generation, target, w, cx);
    }
    fn load_schema(
        &mut self,
        owner: usize,
        generation: u64,
        target: String,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ws) = self
            .spaces
            .iter()
            .find(|c| c.tabs.iter().any(|t| t.id == owner))
        else {
            return;
        };
        let session = ws.session.clone();
        let id = ws.connection["connectionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let job = self
            .runtime
            .spawn(async move { session.schema(&id, &target).await });
        if let Some(tab) = self.tabs_mut().find(|t| t.id == owner) {
            tab.schema_job = Some(job.abort_handle());
        }
        self.complete(job, w, cx, move |s, result, _w, _cx| {
            let Some(tab) = s
                .tabs_mut()
                .find(|t| t.id == owner && t.schema_generation == generation && !t.blocked())
            else {
                return;
            };
            tab.schema_job = None;
            match result {
                Ok(mut v) => {
                    tab.schema = Arc::new(v["payload"].take());
                    tab.grid.use_schema(&tab.schema);
                }
                Err(v) => tab.schema_error = public_error(&v),
            }
            #[cfg(feature = "probe")]
            if s.tab().id == owner {
                s.on_schema(_w, _cx);
            }
            _cx.notify();
        });
        cx.notify();
    }
    fn fields(&self, cx: &App) -> view::Matches {
        let fields = self.tab().schema["fields"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let query = self.tab().filter.read(cx).value();
        view::Matches::matching(fields, &query, |v, q| {
            ["name", "type"].iter().any(|k| {
                v[*k]
                    .as_str()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(q)
            })
        })
    }
    fn edit_json(&mut self, field: Option<&str>, w: &mut Window, cx: &mut Context<Self>) {
        if self.tab().browse.is_some() || self.tab().favorites || self.home {
            return;
        }
        if self.tab().pending.is_some() || self.composing(w, cx) {
            return;
        }
        let result = self.tab().editor.update(cx, |e, cx| match field {
            Some(name) => editor::insert_field(e, name, w, cx),
            None => editor::format_json(e, w, cx),
        });
        let tab = self.tab_mut();
        tab.drawer = false;
        if tab.filter.focus_handle(cx).is_focused(w) {
            tab.editor.update(cx, |e, cx| e.focus(w, cx));
        }
        match result {
            Ok(true) => tab.reset(),
            Ok(false) => {}
            Err(message) => tab.state = Status::Error(message),
        }
        cx.notify();
    }
    fn can_run(&self) -> bool {
        !self.home
            && !self.tab().favorites
            && !self.tab().blocked()
            && self.active().handshake.is_none()
            && !self.active().form
            && !self.tab().target.is_empty()
            && self.running().is_none()
            && self.confirm.is_none()
            && self.active().caps("documentQuery")
    }
    const APPLY_BUSY: &str = "请先等待当前查询结束或停止后再应用。";

    // The wait belongs to the browse tab. Closing it drops its request. Start
    // the next one on its own connection without activating it or moving focus.
    fn start_next_browse(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        loop {
            let space = &mut self.spaces[index];
            let Some((position, first)) = FirstPage::take_next(
                space.running(),
                space
                    .tabs
                    .iter_mut()
                    .enumerate()
                    .filter_map(|(i, t)| Some((i, &mut t.browse.as_mut()?.first_page))),
            ) else {
                return;
            };
            let tab = &space.tabs[position];
            if tab.favorites
                || !space.caps("documentQuery")
                || !space.catalog.contains(&tab.target)
                || !space.can_read_target(&tab.target)
                || !first.matches(
                    &space.connection,
                    &tab.target,
                    space.engine,
                    &tab.editor.read(cx).value(),
                )
            {
                continue;
            }
            self.submit_query(index, position, first.body.into(), None, w, cx);
        }
    }

    fn run(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel.is_some() || !self.can_run() || self.composing(w, cx) {
            return;
        }
        // Programmatic editor updates (including paging) do not emit Change.
        // Save exactly what is submitted even when a run starts in the same turn.
        self.edited(self.active().id, cx);
        let submitted = if let Some(b) = &self.tab().browse {
            let Some(body) = b.submitted.clone() else {
                return;
            };
            body
        } else {
            self.tab().editor.read(cx).value()
        };
        self.submit_query(self.selected, self.active().current, submitted, None, w, cx);
    }
    fn submit_query(
        &mut self,
        index: usize,
        position: usize,
        submitted: SharedString,
        change: Option<view::Submission>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = Instant::now();
        if index == self.selected && position == self.active().current {
            self.cell_change(cx);
        }
        let space = &mut self.spaces[index];
        let sequence = space.sequence + 1;
        let id = space.connection["connectionId"]
            .as_str()
            .unwrap_or_default();
        let tab = &mut space.tabs[position];
        let owner = tab.id;
        let (body, message) =
            match request(id, &tab.target, sequence, space.engine == 2, &submitted) {
                Ok(pair) => pair,
                Err(e) => {
                    if let Some(b) = &mut tab.browse {
                        b.reject(e);
                    } else {
                        tab.state = Status::Error(e);
                    }
                    cx.notify();
                    return;
                }
            };
        space.sequence = sequence;
        if let Some(b) = &mut tab.browse {
            if let Some(change) = change {
                b.commit(change, w, cx);
                tab.editor
                    .update(cx, |e, cx| e.set_value(submitted.clone(), w, cx));
            }
            b.record_request(submitted.clone(), space.engine == 2);
        }
        if self.selected == index
            && space.current == position
            && self.shelf.note == Self::CHECK_TARGET
        {
            self.shelf.note.clear();
        }
        tab.start_grid_request();
        if self.selected == index && space.current == position {
            self.choices = None;
            self.calendar = None;
        }
        tab.state = Status::Running;
        let min_exact_count = tab.browse.as_ref().and_then(|b| b.min_exact_count);
        let session = space.session.clone();
        let record = if tab.browse.is_some() {
            None
        } else {
            self.start_history(cx)
        };
        #[cfg(feature = "probe")]
        let finished = Arc::new(std::sync::OnceLock::new());
        #[cfg(feature = "probe")]
        let worker = finished.clone();
        let invalidation = Arc::new(std::sync::OnceLock::new());
        let access = invalidation.clone();
        let job = self.runtime.spawn(async move {
            let reply = session.browse_with_response(&body, min_exact_count).await;
            if let Err(err) = &reply {
                let issue = query_failure(err);
                if issue.invalidated {
                    let _ = access.set(issue);
                }
            }
            #[cfg(feature = "probe")]
            let _ = worker.set(Instant::now());
            reply
        });
        self.spaces[index].tabs[position].pending = Some(Active {
            record,
            submitted_at: start,
            sequence,
            message,
            abort: job.abort_handle(),
            invalidation,
            start,
            stopped: false,
            snapshot: None,
            #[cfg(feature = "probe")]
            finished,
            #[cfg(feature = "probe")]
            snapshot_at_stop: false,
        });
        self.complete(job, w, cx, move |s, result, w, cx| {
            s.finish(owner, sequence, Some((result, submitted)), w, cx);
        });
        // Do not flash an empty grid for a fast reply. The request and Esc
        // take effect immediately. A redraw from any other source also sees
        // Running. A late timer must not invalidate the next request.
        #[cfg(feature = "probe")]
        if std::env::var_os("SDBP_GP_EAGER").is_some() {
            cx.notify();
            return;
        }
        let delay = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(32));
        cx.spawn(async move |this, cx| {
            delay.await;
            let _ = this.update(cx, |s, cx| {
                if s.tabs_mut()
                    .find(|t| t.id == owner)
                    .and_then(|t| t.pending.as_ref())
                    .is_some_and(|a| a.sequence == sequence && !a.stopped)
                {
                    cx.notify();
                }
            });
        })
        .detach();
    }
    // The tab ID protects against index shifts. The sequence also guards
    // against a queued completion from an earlier execution of this tab.
    fn finish(
        &mut self,
        owner: usize,
        sequence: u64,
        response: Option<(Result<SearchResponse, Value>, SharedString)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let foreground = self.tab().id == owner;
        let Some((index, space)) = self
            .spaces
            .iter_mut()
            .enumerate()
            .find(|(_, space)| space.running() == Some(owner))
        else {
            return;
        };
        let Some(tab) = space.tabs.iter_mut().find(|t| t.id == owner) else {
            return;
        };
        let via = if response.is_some() {
            Completion::Join
        } else {
            Completion::BeforeDraw
        };
        let Some(active) = Active::take_completed(&mut tab.pending, sequence, via) else {
            return;
        };
        if self.selected == index && self.shelf.note == Self::APPLY_BUSY {
            self.shelf.note.clear();
        }
        let closing = space.closing == Some(owner);
        if foreground
            && !closing
            && active
                .snapshot
                .as_ref()
                .is_some_and(|e| e.focus_handle(cx).is_focused(w))
        {
            tab.editor.update(cx, |e, cx| e.focus(w, cx));
        }
        tab.elapsed = active.start.elapsed().as_millis();
        tab.state = match response {
            _ if active.stopped => Status::Cancelled,
            Some((Ok(_), submitted)) if tab.editor.read(cx).value() != submitted => {
                Status::Error("查询内容已更改，已忽略旧结果".into())
            }
            Some((
                Ok(SearchResponse {
                    envelope: mut v,
                    original,
                    facts,
                }),
                submitted,
            )) if matches_response(&v["payload"], &space.connection, &tab.target, sequence) => {
                tab.grid.solr = space.engine == 2;
                tab.grid.set_response(v["payload"].take(), original);
                tab.grid.facts = facts;
                tab.grid.use_schema(&tab.schema);
                tab.grid.set_paging(&submitted);
                if let Some(b) = &tab.browse {
                    tab.grid.order = b.applied.order.clone();
                }
                if tab.grid.incomplete() {
                    Status::Partial
                } else {
                    if let Some(b) = &mut tab.browse {
                        b.remember(&tab.grid);
                    }
                    tab.finish_grid_request();
                    tab.sample_time = Some(searchdbpad_desktop::query::stamp());
                    Status::Success
                }
            }
            Some((Err(v), _)) => {
                let issue = query_failure(&v);
                tab.failure = Some(issue);
                if issue.code == "cancelled" {
                    Status::Cancelled
                } else {
                    Status::Error(issue.message.into())
                }
            }
            _ => Status::Error("目标不匹配，已忽略结果".into()),
        };
        if !matches!(tab.state, Status::Success) {
            tab.cells.close_panels();
        }
        // Even when Stop or Close won the UI race, a confirmed access error
        // invalidates the other tabs before any queued request is released.
        if let Some(issue) = active
            .invalidation
            .get()
            .copied()
            .or_else(|| tab.failure.filter(|f| f.invalidated))
        {
            let target = tab.target.clone();
            // 401 and 403 have the same public code. We cannot prove that
            // another tab (possibly an alias) still has access on this session.
            let connection_wide = matches!(issue.code, "auth_failed" | "connection_not_found");
            let current = space.tabs[space.current].id;
            let mut invalidated_current = false;
            space.generation += 1;
            for affected in &mut space.tabs {
                if affected.target == target || (connection_wide && !affected.target.is_empty()) {
                    invalidated_current |= affected.id == current;
                    affected.schema_generation = space.generation;
                    affected.invalidate_read(issue, w, cx);
                }
            }
            space.readonly();
            if connection_wide {
                space.revoke_session(w, cx);
            }
            if (invalidated_current || connection_wide) && self.selected == index {
                self.choices = None;
                self.calendar = None;
                self.shelf.note.clear();
                self.revoke_data_panel(index);
            }
        }
        let tab = self.spaces[index]
            .tabs
            .iter()
            .find(|t| t.id == owner)
            .unwrap();
        if let Some(record) = &active.record {
            let outcome = match tab.state {
                _ if closing => Outcome::Cancelled,
                Status::Success => Outcome::Success,
                Status::Partial => Outcome::Interrupted,
                Status::Cancelled => Outcome::Cancelled,
                _ => Outcome::Failed,
            };
            let raw = tab.grid.payload();
            let hits =
                (outcome == Outcome::Success).then(|| searchdbpad_desktop::store::HitSummary {
                    total: (!tab.grid.facts.untracked)
                        .then(|| raw["total"].as_u64())
                        .flatten(),
                    lower_bound: raw["totalRelation"] == "gte",
                    server_ms: raw["took"].as_u64(),
                });
            self.complete_history(
                record,
                outcome,
                active.submitted_at.elapsed().as_millis(),
                hits,
                cx,
            );
        }
        if closing {
            self.spaces[index].closing = None;
            self.remove_tab(index, owner, w, cx);
        }
        #[cfg(feature = "probe")]
        if foreground && !closing {
            self.sample(
                &active,
                if via == Completion::Join {
                    "join"
                } else {
                    "frame"
                },
            );
        }
        self.start_next_browse(index, w, cx);
        cx.notify();
    }
    fn stop(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.stop_tab(self.tab().id, w, cx);
    }
    fn stop_tab(&mut self, owner: usize, w: &mut Window, cx: &mut Context<Self>) {
        // Disconnect may drop the entire workspace before finish can run.
        if self.shelf.note == Self::APPLY_BUSY {
            self.shelf.note.clear();
        }
        let space = self.active_mut();
        if let Some(pending) = space
            .tabs
            .iter_mut()
            .find(|t| t.id == owner)
            .and_then(|t| t.pending.as_mut())
            .filter(|a| !a.stopped)
        {
            pending.start = Instant::now();
            pending.stopped = true;
            cx.notify();
            #[cfg(feature = "probe")]
            {
                pending.snapshot_at_stop = pending.snapshot.is_some();
            }
            // Stop can precede the transport registering its request. Drop only
            // this task in that race, then wait for completion before enabling Run.
            if !space
                .session
                .cancel(&pending.message)
                .is_ok_and(|v| v["payload"]["cancelled"] == true)
            {
                pending.abort.abort();
            }
            // A paint may already be queued before the executor delivers
            // JoinHandle. Check once before drawing that frame, never spin.
            let sequence = pending.sequence;
            cx.on_next_frame(w, move |s, w, cx| {
                s.finish(owner, sequence, None, w, cx);
            });
            #[cfg(feature = "probe")]
            if std::env::var_os("SDBP_GP_EAGER").is_some() {
                cx.notify();
            }
        }
    }
    fn theme(&mut self, value: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.layout.theme = value;
        self.store_appearance(cx);
        self.apply_theme(value, w, cx);
    }

    // The recovery transaction is already persisted. Repainting must not
    // advance its revision and invalidate the just-issued undo token.
    fn apply_theme(&mut self, value: usize, w: &mut Window, cx: &mut Context<Self>) {
        Theme::change(
            match value {
                1 => ThemeMode::Light,
                2 => ThemeMode::Dark,
                _ => w.appearance().into(),
            },
            Some(w),
            cx,
        );
        style_fonts(self.ui_font, self.mono, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod cancellation;

fn main() {
    #[cfg(feature = "probe")]
    probe::phase("main");
    let platform = gpui_platform::current_platform(false);
    #[cfg(feature = "probe")]
    probe::phase("windows");
    let app = Application::with_platform(platform).with_assets(gpui_kit_assets::Assets);
    #[cfg(feature = "probe")]
    probe::phase("app");
    // Warm Kit 1.1's Windows monospace check, including its fixed fallback
    // sentinel (theme/mono_font.rs), while GPUI attaches the graphics device.
    // The normal synchronous theme check still runs and chooses the font.
    #[cfg(windows)]
    {
        #[cfg(feature = "probe")]
        let warm = std::env::var_os("SDBP_GP_SERIAL_FONTS").is_none();
        #[cfg(not(feature = "probe"))]
        let warm = true;
        if warm {
            let text = app.text_system();
            app.background_executor()
                .spawn(async move {
                    #[cfg(feature = "probe")]
                    probe::phase("fontsBegin");
                    text.prewarm_fonts(&[
                        font("Consolas"),
                        font("gpui-kit-font-that-is-not-installed"),
                        font(".SystemUIFont"),
                    ]);
                    #[cfg(feature = "probe")]
                    probe::phase("fontsEnd");
                })
                .detach();
        }
    }
    app.run(|cx| {
        #[cfg(feature = "probe")]
        probe::phase("platform");
        gpui_component::init(cx);
        #[cfg(feature = "probe")]
        probe::phase("components");
        gpui_component::set_locale("zh-CN");
        menu::install(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let size = size(px(1366.), px(768.));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
            window_min_size: Some(gpui::size(px(620.), px(440.))),
            titlebar: Some(TitlebarOptions {
                title: Some("SearchDBPad   ·   原生工作台".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        #[cfg(feature = "probe")]
        probe::phase("options");
        let open = cx.open_window(options, |w, cx| {
            #[cfg(feature = "probe")]
            probe::phase("window");
            let view = cx.new(|cx| Workbench::new(w, cx));
            #[cfg(feature = "probe")]
            probe::phase("view");
            cx.new(|cx| Root::new(view, w, cx))
        });
        cx.spawn(async move |cx| {
            if open.await.is_err() {
                cx.update(|cx| cx.quit());
            } else {
                cx.update(|cx| cx.activate(true));
            }
        })
        .detach();
    });
}
