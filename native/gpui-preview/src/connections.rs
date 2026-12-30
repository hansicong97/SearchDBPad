//! Live sessions are memory-only. A connection attempt, its catalog
//! and every subsequent read share exactly one transport session.
use super::*;

/// Both indices can change while a form is open. Only the blank tab allocated
/// for this form may be removed implicitly, never a pre-existing session.
#[derive(Clone, Copy)]
pub(super) struct FormOrigin {
    space: usize,
    tab: usize,
    home: bool,
    placeholder: Option<usize>,
}

impl FormOrigin {
    fn disposable(&self, tab: usize, empty: bool) -> bool {
        self.placeholder == Some(tab) && empty
    }
}

pub(super) struct Reconnect {
    space: usize,
    generation: u64,
    endpoint: Address,
    http: Option<String>,
}

impl Reconnect {
    fn needs_confirmation(discard: bool, mut changes: impl Iterator<Item = bool>) -> bool {
        !discard && changes.any(|changed| changed)
    }

    fn matches(&self, space: usize, generation: u64, endpoint: &Address) -> bool {
        self.space == space && self.generation == generation && self.endpoint.same_server(endpoint)
    }
}

// From Home the last selected tab still owns its editor, undo stack and
// results. A restricted manual lookup may also refer to another open tab.
fn known_tab<'a>(
    name: &str,
    current: usize,
    mut targets: impl Iterator<Item = &'a str> + Clone,
    restricted_home: bool,
) -> Option<usize> {
    if name.is_empty() {
        None
    } else if targets.clone().nth(current) == Some(name) {
        Some(current)
    } else if restricted_home {
        targets.position(|target| target == name)
    } else {
        None
    }
}

fn password(w: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(w, cx).masked(true).placeholder("密码"))
}

// Catalog access denied can represent either 401 or 403. Keep the read-only
// session, but don't replace a credential on an ambiguous authentication result.
fn verified_login(result: &Value, id: &str) -> bool {
    result["kind"] == "connected"
        && result["payload"]["connectionId"] == id
        && result["payload"]["restricted"] == false
}

impl Workspace {
    pub(super) fn new(
        id: usize,
        tab: usize,
        geometry: searchdbpad_desktop::store::Geometry,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Self {
        let search = input("", "搜索连接、资源或收藏", w, cx);
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        let alias = input("", "连接别名（可选）", w, cx);
        cx.subscribe(&alias, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        let url = input("", "IP 地址或域名", w, cx);
        let port = input("", "端口号", w, cx);
        let path = input("", "服务路径，如 /solr", w, cx);
        let user = input("", "用户名", w, cx);
        cx.subscribe_in(&url, w, move |s, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Blur)
                && let Some(ws) = s.spaces.iter_mut().find(|ws| ws.id == id)
            {
                ws.split_typed_address(w, cx);
                cx.notify();
            }
        })
        .detach();
        for (item, edit_url) in [(&url, true), (&port, true), (&path, true), (&user, false)] {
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
            read_revoked: false,
            host: String::new(),
            alias,
            url,
            port,
            path,
            path_visible: false,
            https: false,
            form_mode: FormMode::New,
            remember_password: false,
            user,
            password: password(w, cx),
            basic: false,
            form: true,
            hide_left: geometry.hide_left,
            hide_right: geometry.hide_right,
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
    /// Keep the address for explicit reconnection. No new tab, saved query,
    /// schema callback or catalog refresh may keep using this transport.
    pub(super) fn revoke_session(&mut self, w: &mut Window, cx: &mut App) {
        self.read_revoked = true;
        self.session = Arc::default();
        self.catalog.clear();
        self.expanded_name = None;
        self.search.update(cx, |s, cx| s.set_value("", w, cx));
        self.stop_revoked_transfer();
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
        self.read_revoked = false;
        self.catalog.clear();
        self.expanded_name = None;
        self.collapsed = false;
        self.error.clear();
        self.host.clear();
        self.search.update(cx, |e, cx| e.set_value("", w, cx));
        for tab in &mut self.tabs {
            let target = if self.profile.is_some() && tab.browse.is_none() {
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
    pub(super) fn form_origin(&self) -> FormOrigin {
        FormOrigin {
            space: self.active().id,
            tab: self.tab().id,
            home: self.home,
            placeholder: None,
        }
    }
    pub(super) fn track_form(&mut self, mut origin: FormOrigin, placeholder: bool) {
        let id = self.active().id;
        if placeholder {
            origin.placeholder = Some(self.tab().id);
            self.shelf.forms.entry(id).or_insert(origin);
        } else if id != origin.space {
            // Returning to an already open offline workspace doesn't make
            // that workspace disposable, even if its only editor is blank.
            self.shelf.forms.insert(id, origin);
        }
    }
    pub(super) fn leave_offline_form(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shelf.note == library::PROFILE_LOADED {
            self.shelf.note.clear();
        }
        self.active_mut().clear_password(w, cx);
        let space = self.active();
        let id = space.id;
        let empty = space.connection.is_null()
            && space.endpoint_at_connect.is_none()
            && space.handshake.is_none()
            && !space.transferring()
            && space.tasks.outstanding() == 0
            && space.closing.is_none()
            && !space.dirty
            && space.unused_form(cx);
        let Some(origin) = self.shelf.forms.remove(&id) else {
            self.home = true;
            return;
        };
        if origin.disposable(self.tab().id, empty) {
            self.spaces.remove(self.selected);
            if self.spaces.is_empty() {
                self.append_workspace(w, cx);
            }
        }
        if let Some(index) = self.spaces.iter().position(|ws| ws.id == origin.space) {
            self.selected = index;
            if let Some(tab) = self.active().tabs.iter().position(|t| t.id == origin.tab) {
                self.active_mut().current = tab;
            }
            self.home = origin.home;
        } else {
            self.selected = self.selected.min(self.spaces.len() - 1);
            self.home = !self.active().live();
        }
    }
    pub(super) fn add_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.protect_import(cx) {
            return;
        }
        self.append_workspace(w, cx);
        self.activate_connection(self.next_space, w, cx);
        self.active().url.update(cx, |e, cx| e.focus(w, cx));
    }
    // Closing the last connection and adding a connection both create a new
    // workspace. Keep the same sidebar preferences on both paths.
    fn append_workspace(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.next_space += 1;
        self.next_id += 1;
        self.spaces.push(Workspace::new(
            self.next_space,
            self.next_id,
            self.shelf.store.read().geometry,
            w,
            cx,
        ));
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
        self.shelf.reconnect = None;
        self.choices = None;
        self.calendar = None;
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
            self.ask_close(Close::Connection, w, cx);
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
        self.shelf.forms.remove(&self.spaces[self.selected].id);
        self.shelf.reconnect = None;
        self.spaces.remove(self.selected);
        if self.spaces.is_empty() {
            self.append_workspace(w, cx);
        }
        self.selected = self.selected.min(self.spaces.len() - 1);
        self.show_connection(w, cx);
        if self.active().form && self.active().handshake.is_none() {
            // Closing a neighbor is not a cancellation of this form.
            self.home = self.active().endpoint_at_connect.is_none();
            self.go_home(w, cx);
        }
    }
    pub(super) fn settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.connection_dialog(FormMode::Settings, w, cx);
    }
    pub(super) fn connection_dialog(
        &mut self,
        mode: FormMode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.running().is_none()
            && !self.composing(w, cx)
            && self.confirm.is_none()
            && !self.protect_transfer(cx)
        {
            self.active_mut().readonly();
            self.home = false;
            self.active_mut().form = true;
            self.active_mut().form_mode = mode;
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
    pub(super) const CHECK_TARGET: &str = "已按名称只读打开。请运行查询以核对读取权限。";
    pub(super) fn open_known_resource(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let space = self.active();
        if !space.live() || self.composing(w, cx) || self.confirm.is_some() {
            return;
        }
        let name = space.search.read(cx).value().trim().to_owned();
        if let Some(index) = known_tab(
            &name,
            space.current,
            space.tabs.iter().map(|tab| tab.target.as_str()),
            self.home && space.restricted(),
        ) {
            // Returning from a target inspection must not clear results or undo.
            space.search.update(cx, |e, cx| e.set_value("", w, cx));
            self.active_mut().current = index;
            self.home = false;
            self.restore_focus(w, cx);
            cx.notify();
            return;
        }
        if self.tab().pending.is_some() {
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
            self.shelf.note = Self::CHECK_TARGET.into();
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
            && self.shelf.reconnect.is_none()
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
            if ws.form_mode == FormMode::Opening {
                ws.form_mode = FormMode::Retry;
            }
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
        self.submit_handshake(test, confirmed, false, w, cx)
    }

    pub(super) fn confirm_reconnect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.shelf.reconnect.take() else {
            return;
        };
        cx.notify();
        let ws = self.active();
        if prompt.matches(ws.id, ws.generation, &ws.endpoint(cx)) {
            self.submit_handshake(false, prompt.http, true, w, cx);
        } else {
            self.active_mut().error = "连接信息已变更，请重新确认。".into();
        }
    }

    fn submit_handshake(
        &mut self,
        test: bool,
        confirmed: Option<String>,
        discard_cells: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_connect(w, cx) || self.panel.is_some() || !self.check_address(w, cx) {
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
        if self.active().basic
            && saved.is_none()
            && self.active().password.read(cx).value().is_empty()
        {
            self.active_mut().error = "请填写密码。".into();
            self.active().password.update(cx, |e, cx| e.focus(w, cx));
            if self.active().form_mode == FormMode::Opening {
                self.active_mut().form_mode = FormMode::Password;
            }
            cx.notify();
            return;
        }
        // A new transport id makes even same-host cell keys unreachable.
        // Wait until validation and HTTP consent have both succeeded. Tests
        // and ordinary target changes keep their original session and edits.
        if !test {
            let ws = self.active();
            if Reconnect::needs_confirmation(
                discard_cells,
                ws.tabs
                    .iter()
                    .map(|t| t.cells.has_changes() || t.pending_filters(cx)),
            ) {
                self.shelf.reconnect = Some(Reconnect {
                    space: ws.id,
                    generation: ws.generation,
                    endpoint: address,
                    http: confirmed,
                });
                self.keep_focus.focus(w, cx);
                cx.notify();
                return;
            }
            self.collect_drafts(cx);
            self.shelf.note.clear();
        }
        let space = self.active_mut();
        if !test {
            if discard_cells {
                for tab in &mut space.tabs {
                    tab.cells = Default::default();
                }
            }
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
        let needs_password = space.basic && saved.is_none();
        let remember_for = space
            .profile
            .clone()
            .filter(|_| !test && needs_password && space.remember_password);
        let remember = remember_for.is_some();
        drop(saved);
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
            // Return the exact submitted value only with a successful result.
            // A cancelled job or rejected login never reaches the local store.
            let secret = remember.then(|| cfg["password"].take());
            drop(cfg);
            let list = session.desktop_catalog(&id).await?;
            conn["payload"]["restricted"] = list.is_none().into();
            conn["payload"]["resources"] = json!(list.unwrap_or_default());
            let verified = verified_login(&conn, &id);
            Ok((conn, secret.filter(|_| verified)))
        });
        let token = job.id();
        self.active_mut().handshake = Some(job.abort_handle());
        self.complete(job, w, cx, move |s, result, w, cx| {
            let foreground = s.panel.is_none()
                && s.active().id == owner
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
                    Ok((data, _)) => {
                        let version = data["payload"]["version"].as_str().unwrap_or_default();
                        let catalog = if data["payload"]["restricted"] == true {
                            "目录访问受限".to_string()
                        } else {
                            format!(
                                "{} 个资源",
                                data["payload"]["resources"].as_array().map_or(0, Vec::len)
                            )
                        };
                        let state = if space.endpoint_at_connect.is_some() {
                            "原连接未改变"
                        } else {
                            "尚未连接"
                        };
                        let password = if needs_password {
                            "，连接时请重新输入密码"
                        } else {
                            ""
                        };
                        space.test_message = format!(
                            "测试通过 · {} {version} · {catalog} · {state}{password}",
                            TITLES[address.engine]
                        );
                    }
                    Err(v) => space.error = public_error(&v),
                }
                cx.notify();
                return;
            }
            match result {
                Ok((mut data, secret)) => {
                    s.shelf.forms.remove(&owner);
                    if let Some(id) = remember_for
                        && space.remember_password
                        && space.matched(s.shelf.store.read(), cx) == Some(id.as_str())
                    {
                        if let Some(Value::String(secret)) = secret {
                            if let Err(err) = library::remember_authenticated(
                                &mut s.shelf.store,
                                &id,
                                &address,
                                &secret,
                            ) {
                                s.shelf.note = format!("连接成功，但未记住密码。{}", err.message());
                            }
                        } else {
                            s.shelf.note =
                                "目录访问受限，无法确认认证结果，未更新已记住的密码。".into();
                        }
                    }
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
                    if foreground {
                        if space.hide_left {
                            s.sidebar_focus.focus(w, cx);
                        } else {
                            space.search.update(cx, |e, cx| e.focus(w, cx));
                        }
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
                    space.error = if space.profile.is_some() && space.form_mode == FormMode::Retry {
                        format!("连接信息已保存，但还没连上。{}", public_error(&v))
                    } else {
                        public_error(&v)
                    };
                    space.form = true;
                    space.form_mode = FormMode::Retry;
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
    use super::{Address, FormOrigin, Reconnect, connection_title, known_tab, verified_login};
    use serde_json::json;

    #[test]
    fn only_positive_authentication_for_this_attempt_can_update_a_credential() {
        let mut response =
            json!({"kind":"connected","payload":{"connectionId":"window-3-8","restricted":false}});
        assert!(verified_login(&response, "window-3-8"));
        assert!(!verified_login(&response, "window-3-7"));
        response["payload"]["restricted"] = true.into();
        assert!(!verified_login(&response, "window-3-8"));
        let failure = json!({"kind":"error","payload":{"code":"auth_failed"}});
        assert!(!verified_login(&failure, "window-3-8"));
    }

    #[test]
    fn cancellation_only_removes_the_original_empty_form_tab() {
        let origin = FormOrigin {
            space: 4,
            tab: 21,
            home: false,
            placeholder: Some(23),
        };
        assert!(origin.disposable(23, true));
        assert!(!origin.disposable(23, false));
        assert!(!origin.disposable(21, true));
        assert!(!origin.disposable(24, true));
        let prior_session = FormOrigin {
            placeholder: None,
            ..origin
        };
        assert!(!prior_session.disposable(23, true));
    }

    #[test]
    fn reconnect_checks_background_tabs_and_scopes_consent_to_the_attempt() {
        let changes = [false, true, false];
        assert!(Reconnect::needs_confirmation(false, changes.into_iter()));
        assert!(!Reconnect::needs_confirmation(true, changes.into_iter()));
        assert!(!Reconnect::needs_confirmation(
            false,
            [false; 2].into_iter()
        ));
        let endpoint = Address {
            url: "https://cluster.test:9200".into(),
            username: "demo".into(),
            ..Default::default()
        };
        let prompt = Reconnect {
            space: 2,
            generation: 8,
            endpoint: endpoint.clone(),
            http: None,
        };
        assert!(prompt.matches(2, 8, &endpoint));
        assert!(!prompt.matches(2, 9, &endpoint));
        assert!(!prompt.matches(3, 8, &endpoint));
        assert!(!prompt.matches(
            2,
            8,
            &Address {
                username: "other".into(),
                ..endpoint.clone()
            }
        ));
        assert!(!prompt.matches(
            2,
            8,
            &Address {
                url: "https://cluster.test:9300".into(),
                ..endpoint
            }
        ));
    }

    #[test]
    fn restricted_home_reuses_exact_tab_and_preserves_normal_dsl_target_changes() {
        let targets = ["orders", "refunds", "orders"];
        assert_eq!(known_tab("orders", 2, targets.into_iter(), true), Some(2));
        assert_eq!(known_tab("orders", 1, targets.into_iter(), true), Some(0));
        assert_eq!(known_tab("orders", 1, targets.into_iter(), false), None);
        assert_eq!(known_tab("Orders", 1, targets.into_iter(), true), None);
        assert_eq!(known_tab("", 0, [""].into_iter(), true), None);
    }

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
