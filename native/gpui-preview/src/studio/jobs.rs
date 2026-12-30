use super::*;
use transfer::{Destination, Export, Progress};

type ReplyDocument = Result<searchdbpad_transport::desktop::CurrentDocument, Value>;
pub(super) enum Output {
    Data(Reply),
    Document(ReplyDocument),
    Scanned(Reviewed),
    Complete(Progress),
}
impl Workspace {
    pub(crate) fn transferring(&self) -> bool {
        self.transfer.as_ref().is_some_and(|t| t.task.is_some())
    }
    pub(crate) fn importing(&self) -> bool {
        self.transfer
            .as_ref()
            .and_then(|t| t.task.as_ref())
            .is_some_and(|j| j.kind == JobKind::Import)
    }
    pub(crate) fn tray_label(&self) -> Option<String> {
        let p = self.transfer.as_ref()?;
        let Some(task) = p.task.as_ref() else {
            return Some(
                if p.error {
                    "传输详情 · 请核对"
                } else if p.reviewed.is_some() {
                    "文件预览就绪"
                } else {
                    "传输已完成"
                }
                .into(),
            );
        };
        let phase = if task.signal.cancelled() {
            "停止中"
        } else {
            match task.kind {
                JobKind::Import => "导入",
                JobKind::Export => "导出",
                _ => "预览",
            }
        };
        let stats = task.signal.progress();
        Some(if stats.total > 0 {
            format!("{phase} {}/{}", stats.processed, stats.total)
        } else {
            format!("{phase} {} 条", stats.processed)
        })
    }
}
impl Panel {
    pub(super) fn can_background(&self) -> bool {
        self.page == Transfer
            && self.task.as_ref().is_some_and(|j| {
                matches!(j.kind, JobKind::Scan | JobKind::Import | JobKind::Export)
            })
    }
    fn finish_transfer(&mut self, output: Local<Output>) {
        let Some(task) = self.task.take() else {
            return;
        };
        match output {
            Ok(Output::Scanned(review)) => {
                let msg = format!(
                    "已扫描 {} 条  ·  {:.2} MiB  ·  以下为前 {} 条样例",
                    review.count(),
                    review.bytes() as f64 / 1048576.,
                    review.sample().as_array().map_or(0, Vec::len)
                );
                self.show(review.sample().clone());
                self.reviewed = Some(review);
                self.message(msg, false);
            }
            Ok(Output::Complete(progress)) => {
                self.show(job_summary(&progress));
                self.message(progress.description(), progress.failed > 0);
            }
            Err(error) => {
                let mut message = error.message().to_owned();
                let progress = task.signal.progress();
                self.show(job_summary(&progress));
                if task.kind == JobKind::Import {
                    message.push_str("。已发送的写入可能生效，重试前请核对服务端。");
                }
                self.message(message, true);
            }
            _ => self.message(Failure::Changed.message(), true),
        }
    }
}
impl Workbench {
    pub(crate) fn protect_import(&mut self, cx: &mut Context<Self>) -> bool {
        if self.active().importing() {
            self.panel_error(
                "正在导入。切换连接会撤销写权限，请等待完成或先停止导入。",
                cx,
            );
            return true;
        }
        false
    }
    pub(crate) fn protect_transfer(&mut self, cx: &mut Context<Self>) -> bool {
        if self.active().transferring() {
            self.panel_error(Failure::TransferBusy.message(), cx);
            return true;
        }
        false
    }
    pub(crate) fn stop_background(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self
            .active()
            .transfer
            .as_ref()
            .and_then(|t| t.task.as_ref())
        {
            job.signal.cancel();
            cx.notify();
        }
    }
    pub(super) fn launch(
        &mut self,
        kind: JobKind,
        work: impl FnOnce(Arc<Control>) -> tokio::task::JoinHandle<Local<Output>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let signal = Arc::new(Control::default());
        let id = self.panel().id;
        if self.panel().busy() {
            return;
        }
        let owner = self.active().id;
        let watch = Arc::downgrade(&signal);
        let job = work(signal.clone());
        let p = self.panel_mut();
        p.task = Some(Job { kind, signal });
        p.status.clear();
        p.result = None;
        p.overview = None;
        p.focus.focus(w, cx);
        Self::watch(watch, cx);
        cx.spawn_in(w, async move |this, cx| {
            let result = job.await.unwrap_or(Err(Failure::Request));
            let _ = this.update_in(cx, |s, w, cx| {
                if matches!(kind,JobKind::Scan|JobKind::Import|JobKind::Export) {
                    // A delayed file result belongs to the panel that launched it,
                    // even after switching tabs or opening another workspace.
                    let active = s.active().id==owner;
                    let panel = if active && s.panel.as_ref().is_some_and(|p|p.id==id) {
                        s.panel.as_mut()
                    }else{
                        s.spaces.iter_mut().find(|ws|ws.id==owner)
                            .and_then(|ws|ws.transfer.as_deref_mut())
                            .filter(|p|p.id==id)
                    };
                    if let Some(p)=panel {
                        let refresh=active && kind==JobKind::Import && result.is_ok();
                        p.finish_transfer(result);
                        if refresh {s.refresh_catalog(w,cx);}
                        cx.notify();
                    }
                    if let Some(ws) = s.spaces.iter_mut().find(|ws| ws.id == owner && ws.read_revoked)
                        && ws.transfer.as_ref().is_some_and(|p| p.id == id && !p.busy()) {
                        ws.transfer = None;
                    }
                    return;
                }
                if s.panel.as_ref().is_none_or(|p| p.id != id) {
                    return;
                }
                let Some(task) = s.panel_mut().task.take() else {
                    return;
                };
                match result {
                    Ok(Output::Document(Ok(doc)))=>{
                        let p=s.panel_mut();
                        p.revision=Some(doc.revision);
                        p.modified=false;
                        if p.work==Work::Write(Action::ReplaceDocument) {
                            p.editor.update(cx,|e,cx|e.set_value(query::pretty(&doc.source),w,cx));
                        } else {
                            p.show(doc.source);
                        }
                        s.message("原文已读取。提交时会检查文档版本。",cx);
                    }
                    Ok(Output::Data(Ok(value))) => {
                        if s.panel().page==Tasks {
                            s.update_tasks(&value,cx);
                        }
                        if let Some(task) = value["task"].as_str() {
                            s.active_mut().last_task = task.into();
                            set(&s.panel().principal, task, w, cx);
                        }
                        if let Work::Read(action)=s.panel().work {
                            s.panel_mut().overview=overview::Overview::read(action,&value,s.active().engine==2,&val(&s.panel().principal,cx));
                        }
                        s.panel_mut().show(value);
                        let label = match s.panel().work {
                            Work::Write(Action::CancelTask) => "已请求停止，请再次查询任务状态",
                            Work::Write(
                                Action::Reindex | Action::DeleteByQuery | Action::UpdateByQuery,
                            ) => "服务端已接收任务。点击「任务状态」查看最终结果。",
                            Work::Write(_) => "操作已提交。请刷新结果核对目标状态。",
                            Work::Read(_) => "已读取最新信息",
                        };
                        s.message(label, cx);
                        if task.kind == JobKind::Write {
                            s.panel_mut().modified=false;
                            s.panel_mut().revision=None;
                            s.refresh_catalog(w, cx);
                        }
                    }
                    Ok(Output::Data(Err(error))) | Ok(Output::Document(Err(error)))=>{
                        if error["payload"]["code"]=="conflict" && s.panel().revision.is_some() {
                            s.panel_error("文档已被其他操作修改，本次未覆盖。请保留所需的编辑并重新读取原文。",cx);
                        } else { s.panel_error(public_error(&error),cx); }
                    }
                    Ok(Output::Scanned(_)|Output::Complete(_))=>s.panel_error(Failure::Changed.message(),cx),
                    Err(error) => {
                        let mut msg = error.message().to_owned();
                        if task.kind==JobKind::Write {
                            msg.push_str("。已发送的写入可能生效，重试前请核对服务端。");
                        }
                        s.panel_error(msg, cx)
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn watch(job: std::sync::Weak<Control>, cx: &mut Context<Self>) {
        let tick = cx.background_executor().timer(Duration::from_millis(100));
        cx.spawn(async move |this, cx| {
            tick.await;
            if job.strong_count() > 0 {
                let _ = this.update(cx, |_, cx| {
                    cx.notify();
                    Self::watch(job, cx);
                });
            }
        })
        .detach();
    }
    pub(super) fn cancel_panel_job(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.panel().task {
            job.signal.cancel();
            cx.notify();
        }
    }
    pub(super) fn pick_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel().busy() {
            return;
        }
        let panel = self.panel_mut();
        let id = panel.id;
        let opening = if panel.page == Backup {
            !panel.saving_backup
        } else {
            panel.import
        };
        let saving_backup = panel.saving_backup;
        let ext = panel.format.extension();
        panel.pending_file = true;
        if opening {
            let paths = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: panel.page == Backup,
                prompt: Some("选择文件".into()),
            });
            cx.spawn_in(w, async move |this, cx| {
                let chosen = paths
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .unwrap_or_default();
                let _ = this.update_in(cx, |s, w, cx| s.picked_files(id, chosen, w, cx));
            })
            .detach();
        } else {
            let base = std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .unwrap_or_default();
            let name = if saving_backup {
                "SearchDBPad-backup.sdbpad".to_owned()
            } else {
                format!("searchdbpad-export.{ext}")
            };
            let path = cx.prompt_for_new_path(&base, Some(&name));
            cx.spawn_in(w, async move |this, cx| {
                let chosen = path.await.ok().and_then(Result::ok).flatten();
                let _ = this.update_in(cx, |s, w, cx| s.picked(id, chosen, w, cx));
            })
            .detach();
        }
        cx.notify();
    }
    pub(super) fn picked(
        &mut self,
        id: u64,
        path: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picked_files(id, path.into_iter().collect(), w, cx)
    }
    pub(super) fn picked_files(
        &mut self,
        id: u64,
        paths: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel.as_ref().is_none_or(|p| p.id != id) {
            return;
        }
        self.panel_mut().pending_file = false;
        cx.notify();
        let Some(path) = paths.first().cloned() else {
            self.panel_mut().saving_backup = false;
            return;
        };
        let panel = self.panel_mut();
        panel.reviewed = None;
        panel.result = None;
        panel.path = Some(path.clone());
        if panel.page == Backup {
            panel.backup = None;
            let saving = std::mem::take(&mut panel.saving_backup);
            let include = panel.include_records;
            self.process_backup(paths, saving, include, cx);
        } else {
            if let Some(format) = Format::from_path(&path) {
                panel.format = format;
            }
            if panel.import {
                self.scan(w, cx);
            } else {
                self.message("已选择新文件位置。已有文件不会被覆盖。", cx);
            }
        }
    }
    pub(super) fn scan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.panel().path.clone() else {
            self.panel_error("请选择文件", cx);
            return;
        };
        let solr = self.active().engine == 2;
        self.panel_mut().reviewed = None;
        let format = self.panel().format;
        let runtime = self.runtime.handle().clone();
        self.launch(
            JobKind::Scan,
            move |signal| {
                runtime.spawn_blocking(move || {
                    transfer::preview(&path, format, solr, &signal).map(Output::Scanned)
                })
            },
            w,
            cx,
        );
    }
    fn destination(&self, cx: &App) -> Destination {
        let ws = self.active();
        Destination {
            session: ws.session.clone(),
            id: ws.connection_id(),
            target: val(&self.panel().target, cx),
            solr: ws.engine == 2,
        }
    }
    pub(super) fn request_import(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let p = self.panel();
        let Some(review) = &p.reviewed else {
            self.panel_error("请选择文件并等待预览完成", cx);
            return;
        };
        let target = val(&p.target, cx);
        if !self.active().writes_enabled() || !self.active().catalog.contains(&target) {
            self.panel_error("请先允许写入，并选择当前连接的一个资源", cx);
            return;
        }
        let caution = if p.mode == ImportMode::Replace {
            "先清空目标中的全部文档，再分批导入。此操作无法撤销。"
        } else {
            "保留现有文档，相同主键可能被覆盖。"
        };
        let detail = format!(
            "{}  /  {}\n{} 条 · {} · {}\n{} 已提交的批次不会因停止而撤销。",
            self.address_label(),
            target,
            review.count(),
            review.format().extension(),
            if self.active().engine == 2 {
                p.commit.label()
            } else {
                "完成后刷新"
            },
            caution
        );
        self.panel_mut()
            .prompt(Confirm::Import, "确认批量导入", detail, &target, w, cx);
    }
    pub(super) fn start_import(&mut self, typed: String, w: &mut Window, cx: &mut Context<Self>) {
        if !self.active().writes_enabled() {
            return;
        }
        let dest = self.destination(cx);
        let p = self.panel_mut();
        let Some(reviewed) = p.reviewed.take() else {
            return;
        };
        let (mode, commit) = (p.mode, p.commit);
        let runtime = self.runtime.handle().clone();
        self.launch(
            JobKind::Import,
            move |control| {
                runtime.clone().spawn_blocking(move || {
                    runtime
                        .block_on(dest.import(reviewed, mode, commit, &typed, &control))
                        .map(Output::Complete)
                })
            },
            w,
            cx,
        )
    }
    pub(super) fn export(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let p = self.panel();
        let Some(path) = p.path.clone() else {
            self.panel_error("请先选择文件位置", cx);
            return;
        };
        let Some(limit) = val(&p.count, cx)
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=10000).contains(n))
        else {
            self.panel_error("导出上限为 1 至 10,000 条", cx);
            return;
        };
        let format = p.format;
        let dest = self.destination(cx);
        if !self.active().can_read_target(&dest.target) || dest.target != self.tab().target {
            self.panel_error("请从资源树选择要导出的目标", cx);
            return;
        }
        let Ok(query) = query::body(&self.tab().editor.read(cx).value()) else {
            self.panel_error("请先检查查询内容", cx);
            return;
        };
        let runtime = self.runtime.handle().clone();
        self.launch(
            JobKind::Export,
            move |control| {
                runtime.clone().spawn_blocking(move || {
                    runtime
                        .block_on(dest.export(
                            Export {
                                path,
                                query,
                                format,
                                limit,
                            },
                            &control,
                        ))
                        .map(Output::Complete)
                })
            },
            w,
            cx,
        );
    }
}
fn job_summary(p: &Progress) -> Value {
    json!({"总数":p.total,"处理":p.processed,"成功":p.success,"失败":p.failed,"失败记录序号（从 1 开始，前 20 项）":p.failed_rows,"已确认清空目标":p.cleared,"字节":p.bytes})
}

enum BackupResult {
    Saved(store::legacy::Counts),
    Reviewed(Box<store::legacy::Preview>),
}
impl Workbench {
    fn process_backup(
        &mut self,
        paths: Vec<PathBuf>,
        saving: bool,
        include: bool,
        cx: &mut Context<Self>,
    ) {
        self.collect_drafts(cx);
        let Some(snapshot) = self.shelf.store.snapshot() else {
            self.panel_error(Failure::Protection.message(), cx);
            return;
        };
        let id = self.panel().id;
        self.panel_mut().processing_backup = true;
        cx.notify();
        let task = self.runtime.spawn_blocking(move || {
            if saving {
                let [path] = paths.as_slice() else {
                    return Err(Failure::Format);
                };
                snapshot.backup_to(path, include).map(BackupResult::Saved)
            } else {
                snapshot
                    .preview_files(&paths)
                    .map(Box::new)
                    .map(BackupResult::Reviewed)
            }
        });
        cx.spawn(async move |this,cx|{
            let reply=task.await.unwrap_or(Err(Failure::Io));
            let _=this.update(cx,|s,cx|{
                if s.panel.as_ref().is_none_or(|p|p.id!=id){return;}
                let p=s.panel_mut();
                p.processing_backup=false;
                match reply{
                    Ok(BackupResult::Saved(stats))=>{
                        let msg=format!("备份已加密保存 · {} 个连接、{} 个分组、{} 个收藏、{} 个草稿、{} 条历史。未保存密码。",stats.profiles,stats.folders,stats.favorites,stats.drafts,stats.history);
                        p.message(msg,false);
                    }
                    Ok(BackupResult::Reviewed(backup))=>{
                        let stats=&backup.counts;
                        let message=if backup.items.is_empty(){
                            format!("没有可应用的变更。已跳过 {} 项。",stats.duplicates)
                        } else {
                            let settings=if backup.changes_appearance(){"将替换清单中的本机外观偏好。"}else{""};
                            format!("{settings}待复制 {} 个连接、{} 个分组、{} 个收藏、{} 个草稿和 {} 条历史。跳过 {} 项，{} 个连接需重新输入凭据。不会连接服务器或执行查询。",stats.profiles,stats.folders,stats.favorites,stats.drafts,stats.history,stats.duplicates,stats.reenter)
                        };
                        p.show(json!({"清单":backup.items}));
                        p.backup=Some(*backup);
                        p.message(message,false);
                    }
                    Err(e)=>p.message(e.message(),true)
                }
                cx.notify();
            });
        }).detach();
    }
}
