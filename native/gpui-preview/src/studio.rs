//! Application panels share the selected workspace. The modal focus scope keeps
//! shortcuts and pending confirmations away from the query underneath.
use super::*;
use crate::grid::JsonView;
use searchdbpad_desktop::{
    Failure, Result as Local, query,
    store::{self, History, Text},
    transfer::{self, Control, Format, Reviewed},
};
use searchdbpad_transport::desktop::{Action, Command, Commit, ImportMode, Inspect, Prepared};
use std::{path::PathBuf, time::Duration};

mod authority;
mod builder;
#[cfg(feature = "probe")]
pub(crate) mod driver;
pub(crate) use builder::FormDraft;
mod jobs;
mod manage;
mod overview;
mod parameters;
mod records;
mod task_list;
pub(super) use task_list::TaskList;
mod views;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum Page {
    Library,
    Records,
    Builder,
    Compare,
    Resources,
    Documents,
    Indices,
    Names,
    Tasks,
    Transfer,
    Backup,
    Columns,
    Parameters,
    Preferences,
}
use Page::*;
impl Page {
    fn title(self) -> &'static str {
        match self {
            Library => "连接库",
            Records => "收藏与历史",
            Builder => "查询工具",
            Compare => "结果对比",
            Resources => "服务与资源",
            Documents => "文档",
            Indices => "索引与分片",
            Names => "别名与模板",
            Tasks => "后台任务",
            Transfer => "导入与导出",
            Backup => "配置副本",
            Columns => "结果列",
            Parameters => "查询模板",
            Preferences => "设置与帮助",
        }
    }
    fn available(self, s: &Workspace) -> bool {
        if s.read_revoked && self.uses_session() {
            return false;
        }
        match self {
            Resources | Columns => s.live(),
            Documents => s.caps("documentWrite"),
            Indices => s.caps("indexManagement"),
            Names => s.caps("aliases"),
            Tasks => s.caps("tasks"),
            Transfer => s.caps("importExport"),
            _ => true,
        }
    }
    fn uses_session(self) -> bool {
        !matches!(self, Library | Records | Backup | Preferences)
    }
    fn edits_server_data(self) -> bool {
        matches!(self, Documents | Indices | Names | Tasks)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Read(Inspect),
    Write(Action),
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum View {
    Favorites,
    History,
    Drafts,
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum JobKind {
    Read,
    Write,
    Scan,
    Import,
    Export,
}
struct Job {
    kind: JobKind,
    signal: Arc<Control>,
}
enum Erase {
    Profile(String),
    Folder(String),
    Favorite(String, String),
    Entry(String, String),
    History(String),
    Displayed(String, Vec<String>),
    Drafts(String),
}
#[derive(Clone, Copy)]
enum Leave {
    Close,
    Open(Page),
    Operation(Work),
    Reload,
}
enum Confirm {
    Arm,
    Http {
        url: String,
        test: bool,
    },
    Authority(Box<searchdbpad_desktop::authority::Authority>),
    Discard(Leave),
    Remove(Erase, u64),
    Resume {
        owner: String,
        revision: u64,
        reuse: bool,
    },
    Perform(Box<Prepared>),
    Import,
    Copy,
    Undo,
}
struct Prompt {
    title: String,
    detail: String,
    expected: String,
    confirm: Confirm,
}
pub(super) struct Panel {
    id: u64,
    focus: FocusHandle,
    page: Page,
    status: String,
    error: bool,
    principal: Entity<InputState>,
    target: Entity<InputState>,
    field: Entity<InputState>,
    aux: Entity<InputState>,
    pub(super) count: Entity<InputState>,
    pub(super) solr_mode: usize,
    filter: Entity<InputState>,
    typed: Entity<InputState>,
    editor: Entity<EditorState>,
    result: Option<JsonView>,
    difference: Option<Value>,
    parameters: Option<parameters::Parameters>,
    overview: Option<overview::Overview>,
    task: Option<Job>,
    polling: bool,
    prompt: Option<Prompt>,
    work: Work,
    revision: Option<searchdbpad_transport::desktop::Revision>,
    modified: bool,
    folder: Option<String>,
    remember: bool,
    forget: bool,
    editing: Option<(String, String)>,
    operator: usize,
    view: View,
    original_condition: Option<store::Condition>,
    record_page: usize,
    target_only: bool,
    from_form: Option<bool>,
    format: Format,
    commit: Commit,
    mode: ImportMode,
    import: bool,
    path: Option<PathBuf>,
    reviewed: Option<Reviewed>,
    backup: Option<store::legacy::Preview>,
    pending_file: bool,
    saving_backup: bool,
    include_records: bool,
    processing_backup: bool,
}
impl Panel {
    fn blank(id: u64, page: Page, w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let filter = input(
            "",
            match page {
                Columns | Builder => "筛选字段名",
                Tasks => "筛选任务或状态",
                Resources | Indices | Names => "筛选表格",
                _ => "按名称或目标筛选",
            },
            w,
            cx,
        );
        let mut previous = filter.read(cx).value();
        cx.observe(&filter, move |s, field, cx| {
            let current = field.read(cx).value();
            if current == previous {
                return;
            }
            previous = current;
            if let Some(p) = &mut s.panel
                && p.id == id
            {
                p.record_page = 0;
                if let Some(overview) = &mut p.overview {
                    overview.page = 0;
                }
            }
            cx.notify();
        })
        .detach();
        Self {
            id,
            page,
            focus: cx.focus_handle(),
            status: String::new(),
            error: false,
            principal: input("", "", w, cx),
            target: input("", "", w, cx),
            field: input("", "", w, cx),
            aux: input("", "", w, cx),
            count: input("", "", w, cx),
            solr_mode: 0,
            filter,
            typed: input("", "输入上方要求的名称", w, cx),
            editor: cx.new(|cx| {
                EditorState::new(w, cx)
                    .language("json")
                    .line_number(true)
                    .soft_wrap(false)
                    .default_value("{}")
            }),
            result: None,
            difference: None,
            parameters: None,
            overview: None,
            task: None,
            polling: false,
            prompt: None,
            work: Work::Read(Inspect::Info),
            revision: None,
            modified: false,
            folder: None,
            remember: false,
            forget: false,
            editing: None,
            operator: 0,
            view: View::Favorites,
            original_condition: None,
            record_page: 0,
            target_only: false,
            from_form: None,
            format: Format::Json,
            commit: Commit::Server,
            mode: ImportMode::Append,
            import: false,
            path: None,
            reviewed: None,
            backup: None,
            pending_file: false,
            saving_backup: false,
            include_records: false,
            processing_backup: false,
        }
    }
    pub(super) fn unsent(&self) -> bool {
        self.modified
    }
    pub(super) fn busy(&self) -> bool {
        self.task.is_some() || self.pending_file || self.processing_backup
    }
    fn message(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.error = error;
    }
    fn show(&mut self, v: Value) {
        self.result = Some(JsonView::new(&v));
    }
    fn composing(&self, w: &Window, cx: &App) -> bool {
        self.editor.read(cx).is_composing()
            || self.parameters.as_ref().is_some_and(|p| {
                p.fields
                    .iter()
                    .any(|f| f.read(cx).is_composing() && f.focus_handle(cx).is_focused(w))
            })
            || [
                &self.principal,
                &self.target,
                &self.field,
                &self.aux,
                &self.count,
                &self.filter,
                &self.typed,
            ]
            .into_iter()
            .any(|e| e.read(cx).is_composing() && e.focus_handle(cx).is_focused(w))
    }
    fn prompt(
        &mut self,
        confirm: Confirm,
        title: impl Into<String>,
        detail: impl Into<String>,
        expected: &str,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        self.prompt = Some(Prompt {
            title: title.into(),
            detail: detail.into(),
            expected: expected.into(),
            confirm,
        });
        self.typed = input("", "请核对后输入", w, cx);
        self.error = false;
        self.status.clear();
        if expected.is_empty() {
            self.focus.focus(w, cx)
        } else {
            self.typed.update(cx, |e, cx| e.focus(w, cx));
        }
        cx.notify();
    }
}
impl Panel {
    pub(crate) fn display_focus(&self) -> &FocusHandle {
        &self.focus
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(j) = &self.task {
            j.signal.cancel();
        }
    }
}

impl Workspace {
    pub(super) fn stop_revoked_transfer(&mut self) {
        if let Some(task) = self.transfer.as_ref().and_then(|p| p.task.as_ref()) {
            task.signal.cancel();
        } else {
            self.transfer = None;
        }
    }
}

impl Workbench {
    /// Revoke only panels belonging to the failed workspace. The id guard
    /// in jobs.rs discards delayed completions after the panel disappears.
    pub(super) fn revoke_data_panel(&mut self, owner: usize) {
        if self.selected != owner || !self.panel.as_ref().is_some_and(|p| p.page.uses_session()) {
            return;
        }
        if let Some(panel) = self.panel.take()
            && panel.can_background()
        {
            // Let an in-flight file job report its cancellation and clean up.
            self.spaces[owner].transfer = Some(Box::new(panel));
            self.spaces[owner].stop_revoked_transfer();
        }
        self.sheet = false;
    }
}
fn val(e: &Entity<InputState>, cx: &App) -> String {
    e.read(cx).value().trim().to_owned()
}
fn set(e: &Entity<InputState>, value: impl Into<String>, w: &mut Window, cx: &mut App) {
    let value = value.into();
    e.update(cx, |e, cx| e.set_value(value, w, cx));
}

impl Workbench {
    fn panel(&self) -> &Panel {
        self.panel.as_ref().expect("studio")
    }
    fn panel_mut(&mut self) -> &mut Panel {
        self.panel.as_mut().expect("studio")
    }
    pub(super) fn panel_error(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.panel {
            panel.message(msg, true);
        } else {
            self.shelf.note = msg.into();
        }
        cx.notify();
    }
    fn message(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.panel_mut().message(msg, false);
        cx.notify();
    }
    pub(super) fn modal_composing(&self, w: &Window, cx: &App) -> bool {
        self.panel.as_ref().is_some_and(|p| p.composing(w, cx))
    }
    fn keep_edit(&mut self, next: Leave, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self
            .panel
            .as_ref()
            .is_none_or(|p| !p.modified || p.prompt.is_some())
        {
            return false;
        }
        self.panel_mut().prompt(
            Confirm::Discard(next),
            "放弃未提交的编辑",
            "此操作会丢弃当前管理页中尚未提交的内容。选择取消可继续编辑。",
            "",
            w,
            cx,
        );
        true
    }
    pub(super) fn close_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel.is_none() || self.composing(w, cx) {
            return;
        }
        if self.panel().can_background() {
            self.active_mut().transfer = self.panel.take().map(Box::new);
            self.restore_focus(w, cx);
            cx.notify();
            return;
        }
        if self.panel().busy() {
            self.panel_error("请先等待当前操作完成或点击停止", cx);
            return;
        }
        if self
            .panel()
            .prompt
            .as_ref()
            .is_some_and(|p| matches!(p.confirm, Confirm::Http { .. } | Confirm::Authority(_)))
        {
            self.panel = None;
            self.restore_focus(w, cx);
            cx.notify();
            return;
        }
        if self.panel().prompt.is_some() {
            self.panel_mut().prompt = None;
            self.panel_mut().status.clear();
            self.panel().focus.focus(w, cx);
            cx.notify();
            return;
        }
        if self.keep_edit(Leave::Close, w, cx) {
            return;
        }
        self.remember_condition(cx);
        self.sheet = false;
        self.panel = None;
        self.restore_focus(w, cx);
        cx.notify();
    }
    pub(super) fn resource_section(
        &mut self,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let op = match index {
            0 => Inspect::Info,
            2 => Inspect::Mapping,
            3 => Inspect::Aliases,
            4 => Inspect::Shards,
            5 => Inspect::Settings,
            _ => {
                self.fields_panel(true, w, cx);
                return;
            }
        };
        self.open_with_inspection(
            if index == 3 {
                Page::Names
            } else {
                Page::Resources
            },
            Some(op),
            w,
            cx,
        )
    }
    pub(super) fn open_panel(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        self.open_with_inspection(page, None, w, cx)
    }
    fn open_with_inspection(
        &mut self,
        page: Page,
        inspection: Option<Inspect>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.confirm.is_some()
            || self.composing(w, cx)
            || self
                .panel
                .as_ref()
                .is_some_and(|p| p.busy() || p.prompt.is_some())
        {
            return;
        }
        if self.keep_edit(Leave::Open(page), w, cx) {
            return;
        }
        // A background authorization failure has to close data panels. Do
        // not let a new unsaved management edit start during that interval.
        if page.edits_server_data() && self.active().running().is_some() {
            self.panel_error("此连接正在查询，请等待完成或停止后再打开管理。", cx);
            return;
        }
        if !page.available(self.active()) {
            self.shelf.note = "连接后才能打开这项功能".into();
            cx.notify();
            return;
        }
        if self.panel.is_none() {
            self.remember_focus(w, cx);
        }
        self.remember_condition(cx);
        self.collect_drafts(cx);
        if page == Transfer
            && let Some(transfer) = self.active_mut().transfer.take()
        {
            transfer.focus.focus(w, cx);
            self.panel = Some(*transfer);
            cx.notify();
            return;
        }
        self.sheet = page == Page::Preferences && self.panel.is_none() && !cfg!(feature = "probe");
        self.shelf.panel_sequence += 1;
        let mut next = Panel::blank(self.shelf.panel_sequence, page, w, cx);
        let ws = self.active();
        let tab = self.tab();
        let profile = self
            .owner(cx)
            .and_then(|id| self.shelf.store.read().profile(id).ok());
        next.folder = profile.and_then(|p| p.address.folder.clone());
        set(&next.target, &tab.target, w, cx);
        next.focus.focus(w, cx);
        let mut initial = None;
        match page {
            Library => {
                set(&next.principal, ws.endpoint(cx).name, w, cx);
            }
            Records => {
                let name = if tab.title.is_empty() {
                    format!("查询 {}", tab.id)
                } else {
                    tab.title.clone()
                };
                set(&next.principal, &name, w, cx);
                set(&next.field, name, w, cx);
            }
            Builder => self.prepare_builder(&mut next, w, cx),
            Compare | Columns => {}
            Parameters => {
                let text = tab.text(cx, false);
                match query::template::Template::read(&text.body) {
                    Ok(Some(template)) => {
                        next.parameters =
                            Some(parameters::Parameters::new(text, template, next.id, w, cx))
                    }
                    Ok(None) => {}
                    Err(_) => next.message(
                        "请检查 JSON 和参数定义。同名参数的类型和默认值应完全一致。",
                        true,
                    ),
                }
            }
            Resources => initial = Some(Work::Read(Inspect::Resources)),
            Documents => {
                initial = Some(Work::Write(
                    if tab.current_document().is_some()
                        || tab.cells.details
                        || matches!(
                            tab.state,
                            Status::Running
                                | Status::Partial
                                | Status::Error(_)
                                | Status::Cancelled
                        )
                    {
                        Action::ReplaceDocument
                    } else {
                        Action::CreateDocument
                    },
                ))
            }
            Indices => initial = Some(Work::Read(Inspect::Settings)),
            Names => initial = Some(Work::Read(Inspect::Aliases)),
            Tasks => initial = Some(Work::Read(Inspect::Tasks)),
            Transfer => set(&next.count, "10000", w, cx),
            Preferences if self.sheet => {
                let threshold = match self.display.solr_count {
                    None => 10_000,
                    Some(view::DisplaySettings::EXACT) => {
                        next.solr_mode = 1;
                        10_000
                    }
                    Some(n) => {
                        next.solr_mode = 2;
                        n
                    }
                };
                set(&next.count, threshold.to_string(), w, cx);
                cx.subscribe(&next.count, |_, _, _: &InputEvent, cx| cx.notify())
                    .detach();
            }
            Backup | Preferences => {}
        }
        self.panel = Some(next);
        if let Some(work) = inspection.map(Work::Read).or(initial) {
            self.choose_work(work, w, cx);
        }
        if page == Compare {
            self.show_comparison(cx);
        }
        cx.notify();
    }
    pub(super) fn access(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.active().live() || self.composing(w, cx) || self.confirm.is_some() {
            return;
        }
        if self
            .panel
            .as_ref()
            .is_some_and(|p| p.busy() || p.prompt.is_some())
        {
            return;
        }
        if self.protect_import(cx) {
            return;
        }
        if self.active().restricted() {
            self.panel_error(
                "目录权限不足，此连接仅支持按名称读取。权限变更后请重新连接。",
                cx,
            );
            return;
        }
        if self.active().unlisted() {
            self.panel_error(
                "此查询目标仅支持读取和导出。请先从目录选择单个资源，再启用写入。",
                cx,
            );
            return;
        }
        if self.active().writable {
            self.active_mut().readonly();
            self.shelf.note = "当前连接已恢复只读".into();
            if let Some(p) = &mut self.panel {
                p.message("当前连接已恢复只读", false);
            }
            cx.notify();
            return;
        }
        if self.panel.is_none() {
            self.open_panel(Documents, w, cx);
        }
        if self.panel.is_none() {
            return;
        }
        let host = self.active().host.clone();
        let detail = format!(
            "{}  ·  {}\n允许此连接提交写入，每次仍需预览并确认目标。切换连接、修改设置或重连时恢复只读。",
            self.active().title(cx),
            self.address_label()
        );
        self.panel_mut()
            .prompt(Confirm::Arm, "临时允许写入", detail, &host, w, cx);
    }
    pub(super) fn prompt_http(
        &mut self,
        url: String,
        test: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = url
            .split_once("://")
            .and_then(|(_, s)| s.split('/').next())
            .unwrap_or_default()
            .to_owned();
        if host.is_empty() {
            return;
        }
        self.open_panel(Library, w, cx);
        let Some(panel) = self.panel.as_mut() else {
            return;
        };
        let action = if test { "测试" } else { "连接" };
        let title = format!("仅本次{action}使用未加密的 HTTP");
        let detail = format!(
            "{url}\n服务器身份无法验证，查询和响应可能被查看或修改。请优先使用 HTTPS。仅在可控网络中继续，本次不发送任何凭据。下次连接或测试仍需确认。"
        );
        panel.prompt(Confirm::Http { url, test }, title, detail, &host, w, cx);
    }
    fn address_label(&self) -> String {
        self.active().endpoint_at_connect.as_ref().map_or_else(
            || "未连接".to_owned(),
            |a| format!("{}  ·  {}", TITLES[a.engine], a.url),
        )
    }
    fn confirm_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.panel().busy() {
            return;
        }
        let Some(q) = self.panel().prompt.as_ref() else {
            return;
        };
        let typed = val(&self.panel().typed, cx);
        if !q.expected.is_empty() && typed != q.expected {
            self.panel_error("输入与确认目标不一致，未执行", cx);
            return;
        }
        let prompt = self.panel_mut().prompt.take().unwrap();
        self.panel().focus.focus(w, cx);
        let result: Local<&str> = match prompt.confirm {
            Confirm::Http { url, test } => {
                self.close_panel(w, cx);
                self.begin_handshake(test, Some(url), w, cx);
                return;
            }
            Confirm::Authority(authority) => {
                self.attach_authority(*authority, w, cx);
                return;
            }
            Confirm::Arm => {
                let ws = self.active_mut();
                let endpoint = ws
                    .endpoint_at_connect
                    .as_ref()
                    .map_or("", |a| a.url.as_str());
                match ws.session.enable_writes(&ws.connection_id(), endpoint) {
                    Ok(()) => {
                        ws.writable = true;
                        Ok("已临时允许写入。切换连接或重连后恢复只读。")
                    }
                    Err(_) => Err(Failure::Changed),
                }
            }
            Confirm::Discard(next) => {
                self.panel_mut().modified = false;
                match next {
                    Leave::Close => self.close_panel(w, cx),
                    Leave::Open(page) => self.open_panel(page, w, cx),
                    Leave::Operation(op) => self.choose_work(op, w, cx),
                    Leave::Reload => self.read_document(w, cx),
                }
                return;
            }
            Confirm::Perform(prepared) => {
                self.submit(*prepared, typed, w, cx);
                return;
            }
            Confirm::Import => {
                self.start_import(typed, w, cx);
                return;
            }
            Confirm::Resume {
                owner,
                revision,
                reuse,
            } => self.resume_drafts(owner, revision, reuse, w, cx),
            Confirm::Copy => self.copy_backup(w, cx),
            Confirm::Undo => self.undo_backup(w, cx),
            Confirm::Remove(what, rev) => self.remove_local(what, rev, cx),
        };
        match result {
            Ok(msg) => self.message(msg, cx),
            Err(e) => self.panel_error(e.message(), cx),
        }
    }
}

impl Workbench {
    pub(super) fn stop_modal(&mut self, cx: &mut Context<Self>) {
        self.cancel_panel_job(cx);
    }
}
