//! Live sessions are memory-only. A connection attempt, its catalog
//! and every subsequent read share exactly one transport session.
use super::*;

fn password(w: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(w, cx).masked(true).placeholder("密码"))
}

impl Workspace {
    pub(super) fn new(id: usize, tab: usize, w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let search = input("", "搜索连接、资源或收藏", w, cx);
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        let alias = input("", "连接别名（可选）", w, cx);
        cx.subscribe(&alias, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        let url = input(ENDPOINT, "服务地址", w, cx);
        let user = input("", "用户名", w, cx);
        for (item, edit_url) in [(&url, true), (&user, false)] {
            cx.subscribe_in(item, w, move |s, _, ev: &InputEvent, w, cx| {
                if matches!(ev, InputEvent::Change)
                    && let Some(space) = s.spaces.iter_mut().find(|c| c.id == id)
                {
                    if edit_url {
                        space.authority = None;
                        space.test_message.clear();
                    }
                    space.clear_password(w, cx);
                    space.error.clear();
                    cx.notify();
                }
            })
            .detach();
        }
        Self {
            id,
            session: Arc::default(),
            writable: false,
            profile: None,
            dirty: false,
            draft_session: Default::default(),
            draft_warning: String::new(),
            endpoint_at_connect: None,
            authority: None,
            last_task: String::new(),
            tasks: Default::default(),
            transfer: None,
            engine: 0,
            generation: 0,
            connection: Value::Null,
            host: String::new(),
            alias,
            url,
            user,
            password: password(w, cx),
            basic: false,
            form: true,
            hide_left: false,
            hide_right: false,
            form_folder: None,
            expanded_name: None,
            collapsed: false,
            handshake: None,
            testing: false,
            test_message: String::new(),
            error: String::new(),
            catalog: vec![],
            search,
            tabs: vec![QueryTab::new(tab, false, w, cx)],
            current: 0,
            closing: None,
            sequence: 0,
        }
    }
    pub(super) fn title(&self, cx: &App) -> String {
        connection_title(self.id, &self.alias.read(cx).value())
    }
    pub(super) fn running(&self) -> Option<usize> {
        self.tabs.iter().find(|t| t.pending.is_some()).map(|t| t.id)
    }
    // Cycling engines clears the resource list, results and task handles.
    // A live session or a loaded profile must be left through an explicit close.
    pub(super) fn engine_bound(&self) -> bool {
        self.profile.is_some() || !self.connection.is_null()
    }
    pub(super) fn clear_password(&mut self, w: &mut Window, cx: &mut App) {
        // Discard the masked field's undo history together with its contents.
        self.password = password(w, cx);
        self.test_message.clear();
    }
    pub(super) fn invalidate_connection(&mut self, w: &mut Window, cx: &mut App) {
        self.generation += 1;
        self.readonly();
        self.endpoint_at_connect = None;
        self.last_task.clear();
        self.tasks = Default::default();
        self.transfer = None;
        self.session = Arc::default();
        self.connection = Value::Null;
        self.catalog.clear();
        self.expanded_name = None;
        self.collapsed = false;
        self.error.clear();
        self.host.clear();
        self.search.update(cx, |e, cx| e.set_value("", w, cx));
        for tab in &mut self.tabs {
            let target = if self.profile.is_some() {
                tab.target.clone()
            } else {
                String::new()
            };
            if target.is_empty() && (tab.browse.is_some() || tab.favorites) {
                tab.browse = None;
                tab.favorites = false;
                tab.title.clear();
                tab.editor.update(cx, |e, cx| {
                    e.set_value(if self.engine == 2 { SOLR } else { DSL }, w, cx)
                });
            }
            tab.pinned = None;
            tab.bind(target, self.generation, w, cx);
        }
    }
}

fn connection_title(id: usize, alias: &str) -> String {
    let name = alias.trim();
    if name.is_empty() {
        format!("连接 {id}")
    } else {
        format!("{id} · {}", name.chars().take(48).collect::<String>())
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.session.read_only();
        if let Some(job) = self.handshake.take() {
            job.abort();
        }
    }
}

impl Workbench {
    pub(super) fn active(&self) -> &Workspace {
        &self.spaces[self.selected]
    }
    pub(super) fn active_mut(&mut self) -> &mut Workspace {
        &mut self.spaces[self.selected]
    }
    pub(super) fn tabs_mut(&mut self) -> impl Iterator<Item = &mut QueryTab> {
        self.spaces.iter_mut().flat_map(|c| &mut c.tabs)
    }
    pub(super) fn add_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.protect_import(cx) {
            return;
        }
        self.next_space += 1;
        self.next_id += 1;
        self.spaces
            .push(Workspace::new(self.next_space, self.next_id, w, cx));
        self.activate_connection(self.next_space, w, cx);
        self.active_mut().hide_right = self.shelf.store.read().geometry.hide_right;
        self.active().url.update(cx, |e, cx| e.focus(w, cx));
    }
    pub(super) fn activate_connection(
        &mut self,
        id: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing(w, cx) || id == self.active().id || self.protect_import(cx) {
            return;
        }
        let Some(index) = self.spaces.iter().position(|c| c.id == id) else {
            return;
        };
        self.remember_focus(w, cx);
        self.active_mut().readonly();
        self.shelf.note.clear();
        self.active_mut().clear_password(w, cx);
        self.confirm = None;
        self.selected = index;
        self.show_connection(w, cx);
    }
    fn show_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.home = false;
        self.restore_focus(w, cx);
        cx.notify();
    }
    pub(super) fn cycle_connection(
        &mut self,
        reverse: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = tabs::neighbor(self.selected, self.spaces.len(), reverse);
        self.activate_connection(self.spaces[index].id, w, cx);
    }
    pub(super) fn request_disconnect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.composing(w, cx) && !self.protect_transfer(cx) {
            self.confirm = Some(Close::Connection);
            cx.notify();
        }
    }
    pub(super) fn disconnect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.confirm != Some(Close::Connection) || self.composing(w, cx) {
            return;
        }
        self.confirm = None;
        if let Some(owner) = self.running() {
            self.stop_tab(owner, w, cx);
        }
        self.collect_drafts(cx);
        if let Some((record, elapsed)) = self
            .active()
            .tabs
            .iter()
            .filter_map(|t| t.pending.as_ref())
            .find_map(|a| {
                a.record
                    .clone()
                    .map(|id| (id, a.submitted_at.elapsed().as_millis()))
            })
        {
            self.complete_history(&record, Outcome::Cancelled, elapsed, None, cx);
        }
        // No slot or session is reused. A queued callback for a removed ID
        // cannot deliver a result to the neighbor occupying its old index.
        self.spaces.remove(self.selected);
        if self.spaces.is_empty() {
            self.next_space += 1;
            self.next_id += 1;
            self.spaces
                .push(Workspace::new(self.next_space, self.next_id, w, cx));
        }
        self.selected = self.selected.min(self.spaces.len() - 1);
        self.show_connection(w, cx);
    }
    pub(super) fn settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.running().is_none()
            && !self.composing(w, cx)
            && self.confirm.is_none()
            && !self.protect_transfer(cx)
        {
            self.active_mut().readonly();
            self.home = false;
            self.active_mut().form = true;
            self.active_mut().hide_left = false;
            if self.active().handshake.is_none() {
                self.active().url.update(cx, |e, cx| e.focus(w, cx));
            }
            self.tab_mut().drawer = false;
            cx.notify();
        }
    }
    pub(super) fn locate_target(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx)
            || self.confirm.is_some()
            || self.panel.is_some()
            || self.active().handshake.is_some()
        {
            return;
        }
        let connected = self.active().live();
        let field = if connected {
            self.active().search.clone()
        } else {
            self.active().url.clone()
        };
        let name = self.tab().target.clone();
        self.active_mut().hide_left = false;
        self.tab_mut().drawer = false;
        field.update(cx, |e, cx| {
            if connected && !name.is_empty() {
                e.set_value(name, w, cx);
            }
            e.focus(w, cx);
            e.set_selected_range(0..e.value().len(), cx);
        });
        cx.notify();
    }
    pub(super) fn open_known_resource(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let space = self.active();
        if !space.live()
            || self.composing(w, cx)
            || self.tab().pending.is_some()
            || self.confirm.is_some()
        {
            return;
        }
        let name = space.search.read(cx).value().trim().to_owned();
        if !name.is_empty() && name == self.tab().target {
            // Returning from a target inspection must not clear results or undo.
            space.search.update(cx, |e, cx| e.set_value("", w, cx));
            self.tab().displayed().update(cx, |e, cx| e.focus(w, cx));
            cx.notify();
            return;
        }
        if !space.can_read_target(&name) {
            let hint = if space.restricted() || space.engine == 2 {
                "请输入一个完整的资源名称，不支持通配符、路径或多个目标"
            } else {
                "请输入索引名、别名或前缀模式（如 orders-*）。可用逗号分隔至多 16 个目标。"
            };
            self.panel_error(hint, cx);
            return;
        }
        // Never add a typed name to the server-supplied mutation catalog.
        if !space.catalog.contains(&name) {
            if self.protect_import(cx) {
                return;
            }
            self.active_mut().readonly();
            self.shelf.note = "已按名称只读打开。请运行查询以核对读取权限。".into();
        }
        self.active()
            .search
            .update(cx, |e, cx| e.set_value("", w, cx));
        self.home = false;
        if self.tab().browse.is_some() || self.tab().favorites {
            self.add_tab(w, cx)
        }
        self.select(name, w, cx);
    }

    pub(super) fn can_connect(&self, w: &Window, cx: &App) -> bool {
        self.active().form
            && !self.active().transferring()
            && self.active().handshake.is_none()
            && self.running().is_none()
            && self.confirm.is_none()
            && !self.composing(w, cx)
    }
    pub(super) fn connect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.begin_handshake(false, None, w, cx)
    }
    pub(super) fn try_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.begin_handshake(true, None, w, cx)
    }
    pub(super) fn stop_handshake(&mut self, cx: &mut Context<Self>) {
        let ws = self.active_mut();
        if let Some(job) = ws.handshake.take() {
            job.abort();
            ws.test_message = if ws.testing {
                "已停止测试"
            } else {
                "已停止连接"
            }
            .into();
            ws.testing = false;
            cx.notify();
        }
    }
    pub(super) fn begin_handshake(
        &mut self,
        test: bool,
        confirmed: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_connect(w, cx) || self.panel.is_some() {
            return;
        }
        let address = self.active().endpoint(cx);
        if confirmed.as_ref().is_some_and(|url| *url != address.url) {
            self.active_mut().error = "地址已改变，请重新核对".into();
            cx.notify();
            return;
        }
        if !searchdbpad_transport::valid_endpoint(ENGINES[address.engine], &address.url) {
            let ws = self.active_mut();
            ws.clear_password(w, cx);
            ws.test_message.clear();
            ws.error = "地址无效。请使用 HTTP 或 HTTPS 基址，不要包含凭据或查询参数。".into();
            cx.notify();
            return;
        }
        if let Some(authority) = self.active().authority.as_ref() {
            if authority.root.endpoint() != address.url {
                self.active_mut().authority = None;
                self.active_mut().clear_password(w, cx);
                self.active_mut().error = "服务地址已更改，请重新选择证书。".into();
                cx.notify();
                return;
            }
            if self.active().basic && self.active().password.read(cx).value().is_empty() {
                self.active_mut().error = "临时证书不自动使用已保存的密码，请手动填写密码。".into();
                cx.notify();
                return;
            }
        }
        if address.needs_http_consent() {
            if self.active().basic {
                let ws = self.active_mut();
                ws.clear_password(w, cx);
                ws.test_message.clear();
                ws.error = "远程 Basic 需要受信的 HTTPS。未发送凭据或连接请求。".into();
                cx.notify();
                return;
            }
            if confirmed.is_none() {
                self.prompt_http(address.url, test, w, cx);
                return;
            }
            #[cfg(feature = "probe")]
            if self.probe.is_some() {
                self.active_mut().error = "隔离测试只允许本机回环".into();
                cx.notify();
                return;
            }
        }
        if !test {
            self.collect_drafts(cx);
            self.shelf.note.clear();
        }
        self.active_mut().test_message.clear();
        self.active_mut().error.clear();
        let profile = self.owner(cx).map(str::to_owned);
        let saved = if let Some(owner) = &profile
            && self.active().authority.is_none()
            && self.active().basic
            && self.active().password.read(cx).value().is_empty()
        {
            match self.shelf.store.read().unlock(owner) {
                Ok(v) => v,
                Err(e) => {
                    self.active_mut().error = e.message().to_owned();
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        let space = self.active_mut();
        if !test {
            space.profile = profile;
            space.invalidate_connection(w, cx);
        }
        space.testing = test;
        let url = address.url.clone();
        let owner = space.id;
        let initial_tab = space.tabs[space.current].id;
        let attempt = space.generation;
        let id = format!("window-{owner}-{attempt}");
        let authority = space.authority.take();
        let mut cfg = json!({"connectionId":id,"engineType":ENGINES[space.engine],"url":url});
        if space.basic {
            cfg["username"] = address.username.clone().into();
            cfg["password"] = saved
                .as_ref()
                .map_or_else(
                    || space.password.read(cx).value().to_string(),
                    |s| s.as_str().to_owned(),
                )
                .into();
        }
        space.clear_password(w, cx);
        // The check may target an edited endpoint. Never reconfigure the live
        // session, grant access, reset a query or attach a different profile.
        let session = if test {
            Arc::<Session>::default()
        } else {
            space.session.clone()
        };
        let job = self.runtime.spawn(async move {
            let mut conn = if let Some(authority) = authority {
                session
                    .connect_with_root(&cfg.to_string(), authority.root)
                    .await?
            } else if let Some(endpoint) = confirmed {
                session
                    .connect_confirmed_http(&cfg.to_string(), &endpoint)
                    .await?
            } else {
                session.connect_desktop(&cfg.to_string()).await?
            };
            drop(cfg);
            let list = session.desktop_catalog(&id).await?;
            conn["payload"]["restricted"] = list.is_none().into();
            conn["payload"]["resources"] = json!(list.unwrap_or_default());
            Ok(conn)
        });
        let token = job.id();
        self.active_mut().handshake = Some(job.abort_handle());
        self.complete(job, w, cx, move |s, result, w, cx| {
            let foreground = s.panel.is_none()
                && s.active().id == owner
                && !s.active().hide_left
                && s.tab().id == initial_tab
                && !s.composing(w, cx);
            let Some(space) = s
                .spaces
                .iter_mut()
                .find(|c| c.id == owner && c.generation == attempt)
            else {
                return;
            };
            // Stopping and retrying a test keeps the same generation. Only
            // the exact active handle may publish a completion.
            if space.handshake.as_ref().is_none_or(|h| h.id() != token) {
                return;
            }
            space.handshake = None;
            space.testing = false;
            if test {
                match result {
                    Ok(data) => {
                        let version = data["payload"]["version"].as_str().unwrap_or_default();
                        let catalog = if data["payload"]["restricted"] == true {
                            "目录访问受限".to_string()
                        } else {
                            format!(
                                "{} 个资源",
                                data["payload"]["resources"].as_array().map_or(0, Vec::len)
                            )
                        };
                        space.test_message = format!(
                            "测试通过 · {} {version} · {catalog}",
                            TITLES[address.engine]
                        );
                    }
                    Err(v) => space.error = public_error(&v),
                }
                cx.notify();
                return;
            }
            match result {
                Ok(mut data) => {
                    space.connection = data["payload"].take();
                    space.catalog = space.connection["resources"]
                        .take()
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect();
                    space.form = false;
                    space.hide_left = s.shelf.store.read().geometry.hide_left;
                    space.endpoint_at_connect = Some(address);
                    space.host = url
                        .split_once("://")
                        .and_then(|(_, v)| v.split('/').next())
                        .unwrap_or_default()
                        .to_owned();
                    let mut restored = vec![];
                    if space.profile.is_some() {
                        let connection = space.connection_id();
                        for tab in &mut space.tabs {
                            if !tab.target.is_empty()
                                && space.session.valid_read_target(&connection, &tab.target)
                            {
                                restored.push((tab.id, tab.target.clone()));
                            } else if !tab.target.is_empty() {
                                tab.target.clear();
                                s.shelf.note = "部分草稿的目标已不可用，请重新选择".into();
                            }
                        }
                    }
                    if foreground && !space.hide_left {
                        space.search.update(cx, |e, cx| e.focus(w, cx));
                    }
                    for (tab, target) in restored {
                        s.load_schema(tab, attempt, target, w, cx);
                    }
                    if foreground {
                        #[cfg(feature = "probe")]
                        if owner == 1
                            && let Some(probe) = &s.probe
                            && probe.initial_selection(attempt, s.active().engine)
                        {
                            let target = if probe.manual_input {
                                "orders"
                            } else {
                                "sdbp-orders-a"
                            };
                            let target = if s.active().engine == 2 {
                                std::env::var("SDBP_FIXTURE_ID").unwrap_or_default()
                            } else {
                                target.to_owned()
                            };
                            s.select(target, w, cx);
                        }
                    }
                }
                Err(v) => {
                    space.session = Arc::default();
                    space.error = public_error(&v);
                    space.form = true;
                    if foreground {
                        let retry = if space.basic && v["payload"]["code"] == "auth_failed" {
                            &space.password
                        } else {
                            &space.url
                        };
                        retry.update(cx, |e, cx| e.focus(w, cx));
                    }
                }
            }
            cx.notify();
        });
        cx.notify()
    }
}

#[cfg(test)]
mod tests {
    use super::connection_title;

    #[test]
    fn duplicate_aliases_still_show_their_distinct_ids() {
        assert_eq!(connection_title(3, "   "), "连接 3");
        assert_eq!(connection_title(3, " 北京 "), "3 · 北京");
        assert_ne!(connection_title(2, "北京"), connection_title(3, "北京"));
        assert_eq!(
            connection_title(2, &"🌐".repeat(60)),
            format!("2 · {}", "🌐".repeat(48))
        );
    }
}
