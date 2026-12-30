use super::*;
use jobs::Output;

const RESOURCES: &[Work] = &[
    Work::Read(Inspect::Resources),
    Work::Read(Inspect::Info),
    Work::Read(Inspect::Health),
    Work::Read(Inspect::Schema),
    Work::Read(Inspect::Mapping),
    Work::Read(Inspect::Settings),
    Work::Read(Inspect::Nodes),
    Work::Read(Inspect::Shards),
];
const DOCUMENTS: &[Work] = &[
    Work::Write(Action::CreateDocument),
    Work::Write(Action::ReplaceDocument),
    Work::Write(Action::DeleteDocument),
];
const INDICES: &[Work] = &[
    Work::Read(Inspect::Settings),
    Work::Read(Inspect::Mapping),
    Work::Read(Inspect::Shards),
    Work::Read(Inspect::Nodes),
    Work::Write(Action::CreateIndex),
    Work::Write(Action::OpenIndex),
    Work::Write(Action::CloseIndex),
    Work::Write(Action::Settings),
    Work::Write(Action::Mapping),
    Work::Write(Action::Refresh),
    Work::Write(Action::Flush),
    Work::Write(Action::Merge),
    Work::Write(Action::ClearCache),
    Work::Write(Action::MoveShard),
    Work::Write(Action::CancelAllocation),
    Work::Write(Action::DeleteIndex),
];
const NAMES: &[Work] = &[
    Work::Read(Inspect::Aliases),
    Work::Write(Action::AddAlias),
    Work::Write(Action::RemoveAlias),
    Work::Read(Inspect::Templates),
    Work::Read(Inspect::Template),
    Work::Write(Action::PutTemplate),
    Work::Write(Action::DeleteTemplate),
    Work::Read(Inspect::LegacyTemplate),
    Work::Write(Action::PutLegacyTemplate),
    Work::Write(Action::DeleteLegacyTemplate),
];
const TASKS: &[Work] = &[
    Work::Read(Inspect::Tasks),
    Work::Read(Inspect::Task),
    Work::Write(Action::Reindex),
    Work::Write(Action::UpdateByQuery),
    Work::Write(Action::DeleteByQuery),
    Work::Write(Action::CancelTask),
];
impl Work {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Read(a) => a.label(),
            Self::Write(a) => a.label(),
        }
    }
    pub(super) fn needs_target(self) -> bool {
        match self {
            Self::Read(a) => a.needs_resource(),
            Self::Write(a) => !a.is_template() && a != Action::CancelTask,
        }
    }
    pub(super) fn name(self) -> Option<&'static str> {
        match self {
            Self::Read(Inspect::Task) | Self::Write(Action::CancelTask) => Some("任务 ID"),
            Self::Read(Inspect::Template | Inspect::LegacyTemplate) => Some("模板名称"),
            Self::Write(a) if a.is_template() => Some("模板名称"),
            Self::Write(Action::AddAlias | Action::RemoveAlias) => Some("别名"),
            Self::Write(Action::CreateDocument) => Some("文档 ID（ES 可留空）"),
            Self::Write(Action::ReplaceDocument | Action::DeleteDocument) => Some("文档 ID"),
            _ => None,
        }
    }
    pub(super) fn available(self, s: &Workspace) -> bool {
        let modern = s.engine == 1
            || s.connection["version"].as_str().is_some_and(|version| {
                let mut n = version.split('.').filter_map(|p| p.parse::<u32>().ok());
                (n.next().unwrap_or(0), n.next().unwrap_or(0)) >= (7, 8)
            });
        match self {
            Self::Read(r) => (s.engine != 2 || r.solr()) && (r != Inspect::Template || modern),
            Self::Write(a) => {
                s.caps(a.capability().as_str()) && (!a.is_template() || a.legacy() || modern)
            }
        }
    }
}
impl Page {
    pub(super) fn operations(self) -> &'static [Work] {
        match self {
            Resources => RESOURCES,
            Documents => DOCUMENTS,
            Indices => INDICES,
            Names => NAMES,
            Tasks => TASKS,
            _ => &[],
        }
    }
}
/// A target tab may outlive both its results and permission to read them.
/// Switching operations must never carry over an earlier document's ID.
fn document_defaults(
    action: Action,
    target: &str,
    status: &Status,
    inspected: Option<(&Value, String)>,
) -> (String, String) {
    if *status == Status::Success {
        if action == Action::CreateDocument {
            return (target.into(), String::new());
        }
        if let Some((hit, id)) = inspected
            && !id.is_empty()
        {
            return (hit["index"].as_str().unwrap_or(target).into(), id);
        }
    }
    (String::new(), String::new())
}

fn seed(a: Action, target: &str) -> Value {
    use Action::*;
    match a {
        CreateIndex => {
            json!({"settings":{"number_of_shards":1,"number_of_replicas":0},"mappings":{"properties":{}}})
        }
        Settings => json!({"index":{"refresh_interval":"1s"}}),
        Mapping => json!({"properties":{"new_field":{"type":"keyword"}}}),
        Merge => json!({"max_num_segments":1}),
        PutTemplate | PutLegacyTemplate => {
            json!({"index_patterns":["sample-*"],"settings":{"number_of_replicas":1}})
        }
        MoveShard => json!({"shard":0,"from_node":"","to_node":""}),
        CancelAllocation => json!({"shard":0,"node":"","allow_primary":false}),
        Reindex => json!({"source":{"index":target},"dest":{"index":"","op_type":"create"}}),
        UpdateByQuery => {
            json!({"query":{"match_none":{}},"script":{"source":"ctx._source.stage = params.val","params":{"val":"reviewed"}}})
        }
        DeleteByQuery => json!({"query":{"match_none":{}}}),
        _ => json!({}),
    }
}
impl Workbench {
    pub(super) fn choose_work(&mut self, work: Work, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel().busy() || !work.available(self.active()) || self.composing(w, cx) {
            return;
        }
        if self.keep_edit(Leave::Operation(work), w, cx) {
            return;
        }
        let ws = self.active();
        let tab = self.tab();
        let mut value = json!({});
        let mut target = tab.target.clone();
        let mut name = if work.name() == self.panel().work.name() {
            val(&self.panel().principal, cx)
        } else {
            String::new()
        };
        if work.name() == Some("任务 ID") && !ws.last_task.is_empty() {
            name = ws.last_task.clone();
        }
        if let Work::Write(a) = work {
            value = seed(a, &target);
            if a == Action::CreateIndex {
                target.clear();
            }
            if a.is_document() {
                (target, name) =
                    document_defaults(a, &tab.target, &tab.state, tab.current_document());
            }
        }
        let p = self.panel_mut();
        p.status.clear();
        p.error = false;
        if matches!(
            work,
            Work::Write(Action::ReplaceDocument | Action::DeleteDocument)
        ) && target.is_empty()
        {
            p.message("没有可带入的记录。请先核对目标和文档 ID。", false);
        }
        p.overview = None;
        if p.page != Tasks {
            set(&p.filter, "", w, cx);
        }
        p.work = work;
        p.modified = false;
        p.revision = None;
        p.result = None;
        p.prompt = None;
        set(&p.target, target, w, cx);
        set(&p.principal, name, w, cx);
        p.editor = cx.new(|cx| {
            EditorState::new(w, cx)
                .language("json")
                .line_number(true)
                .soft_wrap(false)
                .default_value(query::pretty(&value))
        });
        cx.subscribe(&p.editor, |s, editor, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(p) = s.panel.as_mut().filter(|p| p.editor == editor)
            {
                p.modified = true;
                cx.notify();
            }
        })
        .detach();
        p.focus.focus(w, cx);
        if matches!(
            work,
            Work::Write(Action::ReplaceDocument | Action::DeleteDocument)
        ) && !val(&p.principal, cx).is_empty()
        {
            self.read_document(w, cx);
        }
        if matches!(work,Work::Read(r) if !r.needs_name()&&(!r.needs_resource()||!self.tab().target.is_empty()))
        {
            self.inspect(w, cx);
        }
        cx.notify();
    }
    pub(super) fn inspect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let p = self.panel();
        let Work::Read(action) = p.work else { return };
        let (target, name) = (val(&p.target, cx), val(&p.principal, cx));
        if (action.needs_name() && name.is_empty())
            || (action.needs_resource() && target.is_empty())
        {
            self.panel_error("请填写目标或名称", cx);
            return;
        }
        let s = &self.active();
        let (session, id) = (s.session.clone(), s.connection_id());
        let runtime = self.runtime.handle().clone();
        self.launch(
            JobKind::Read,
            move |control| {
                runtime.spawn(async move {
                    control
                        .wait(session.inspect(&id, action, &target, &name))
                        .await
                        .map(Output::Data)
                })
            },
            w,
            cx,
        )
    }
    pub(super) fn read_document(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel().busy() || self.composing(w, cx) || self.keep_edit(Leave::Reload, w, cx) {
            return;
        }
        let p = self.panel_mut();
        p.revision = None;
        let (target, name) = (val(&p.target, cx), val(&p.principal, cx));
        if target.is_empty() || name.is_empty() {
            self.panel_error("先输入资源和文档 ID，再读取原文", cx);
            return;
        }
        let ws = self.active();
        let (session, id) = (ws.session.clone(), ws.connection_id());
        let runtime = self.runtime.handle().clone();
        self.launch(
            JobKind::Read,
            move |control| {
                runtime.spawn(async move {
                    control
                        .wait(session.document(&id, &target, &name))
                        .await
                        .map(Output::Document)
                })
            },
            w,
            cx,
        );
    }
    pub(super) fn prepare_write(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.protect_transfer(cx) {
            return;
        }
        if !self.active().writes_enabled() {
            self.access(w, cx);
            return;
        }
        let panel = self.panel();
        let Work::Write(action) = panel.work else {
            return;
        };
        let name = val(&panel.principal, cx);
        let target = val(&panel.target, cx);
        let body = if action.has_body() {
            match searchdbpad_transport::desktop::parse_document(&panel.editor.read(cx).value()) {
                Ok(v) if v.is_object() => v,
                _ => {
                    self.panel_error("需要完整 JSON 对象。请检查数字精度、重复键和文档大小。", cx);
                    return;
                }
            }
        } else {
            json!({})
        };
        let commit = if self.active().engine == 2 {
            panel.commit
        } else {
            Commit::Server
        };
        let mut cmd = Command::new(action, &target)
            .named(&name)
            .with(body)
            .commit(commit);
        if matches!(action, Action::ReplaceDocument | Action::DeleteDocument) {
            let Some(revision) = panel
                .revision
                .as_ref()
                .filter(|r| r.matches(&target, &name))
            else {
                self.panel_error("请先读取此目标的最新文档，核对原文后再提交", cx);
                return;
            };
            cmd = cmd.against(revision);
        }
        let prepared = match self
            .active()
            .session
            .prepare(&self.active().connection_id(), cmd)
        {
            Ok(x) => x,
            Err(e) => {
                self.panel_error(public_error(&e), cx);
                return;
            }
        };
        let mut detail = self.address_label();
        if panel.work.needs_target() {
            detail.push_str(&format!("\n资源    {target}"));
        }
        if let Some(label) = panel.work.name() {
            detail.push_str(&format!("\n{label}    {name}"));
        }
        if self.active().engine == 2 {
            detail.push_str(&format!("\nSolr 提交    {}", commit.label()));
        }
        if action == Action::Reindex {
            detail.push_str(&format!("\n写入目标    {}", prepared.confirmation()));
        }
        detail.push_str("\n提交后无法通过关闭此窗口撤销。");
        if action.has_body() {
            self.panel_mut().show(prepared.command().body.clone());
        } else {
            self.panel_mut().result = None;
        }
        let expected = prepared.confirmation().to_owned();
        self.panel_mut().prompt(
            Confirm::Perform(Box::new(prepared)),
            format!("确认{}", action.label()),
            detail,
            &expected,
            w,
            cx,
        );
    }
    pub(super) fn submit(
        &mut self,
        prepared: Prepared,
        typed: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.active().writes_enabled() || self.protect_transfer(cx) {
            return;
        }
        let s = self.active().session.clone();
        let runtime = self.runtime.handle().clone();
        self.launch(
            JobKind::Write,
            move |ctl| {
                runtime.spawn(
                    async move { ctl.wait(s.apply(prepared, &typed)).await.map(Output::Data) },
                )
            },
            w,
            cx,
        )
    }
    pub(crate) fn refresh_catalog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.active();
        if !ws.live() {
            return;
        }
        let id = ws.connection_id();
        let owner = ws.id;
        let session = ws.session.clone();
        let job = self
            .runtime
            .spawn(async move { session.resources(&id).await });
        self.complete(job, w, cx, move |s, reply, w, cx| {
            let Some(ws) = s.spaces.iter_mut().find(|v| v.id == owner) else {
                return;
            };
            let Ok(r) = reply else { return };
            if !ws.live() || ws.connection["connectionId"] != r["payload"]["connectionId"] {
                return;
            }
            let Some(resources) = r["payload"]["resources"].as_array() else {
                return;
            };
            let old = std::mem::take(&mut ws.catalog);
            ws.catalog = resources
                .iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect();
            let mut reload = vec![];
            for tab in &mut ws.tabs {
                if tab.pending.is_some() || tab.target.is_empty() || tab.blocked() {
                    continue;
                }
                ws.generation += 1;
                if old.contains(&tab.target) && !ws.catalog.contains(&tab.target) {
                    tab.bind(String::new(), ws.generation, w, cx);
                } else {
                    if let Some(task) = tab.schema_job.take() {
                        task.abort();
                    }
                    tab.schema_generation = ws.generation;
                    reload.push((tab.id, ws.generation, tab.target.clone()));
                }
            }
            for (id, g, target) in reload {
                s.load_schema(id, g, target, w, cx);
            }
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Status, document_defaults, json};
    #[test]
    fn document_prefill_requires_a_current_complete_sample() {
        let hit = json!({"index":"orders-2026"});
        let selected = || Some((&hit, "order-1".to_owned()));
        let empty = (String::new(), String::new());
        for action in [
            Action::CreateDocument,
            Action::ReplaceDocument,
            Action::DeleteDocument,
        ] {
            for status in [
                Status::Idle,
                Status::Running,
                Status::Partial,
                Status::Cancelled,
                Status::Error(String::new()),
            ] {
                assert_eq!(
                    document_defaults(action, "orders", &status, selected()),
                    empty
                );
            }
        }
        for action in [Action::ReplaceDocument, Action::DeleteDocument] {
            assert_eq!(
                document_defaults(action, "orders", &Status::Success, None),
                empty
            );
            assert_eq!(
                document_defaults(action, "orders", &Status::Success, selected()),
                ("orders-2026".into(), "order-1".into())
            );
        }
        assert_eq!(
            document_defaults(
                Action::CreateDocument,
                "orders",
                &Status::Success,
                selected()
            ),
            ("orders".into(), String::new())
        );
    }
}
