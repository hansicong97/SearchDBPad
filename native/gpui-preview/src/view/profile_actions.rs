use super::*;

#[derive(Clone, Copy)]
enum Action {
    Open,
    Edit,
    Transfer,
    Close,
}

impl Workbench {
    pub(super) fn reconnect_session(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.activate_connection(id, w, cx);
        // Switching workspaces can be vetoed by an active import.
        if self.active().id == id && self.active().read_revoked {
            self.connection_dialog(FormMode::Retry, w, cx);
        }
    }

    pub(crate) fn open_saved(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.confirm.is_some() {
            return;
        }
        if let Err(err) = self.load_profile(id, w, cx) {
            self.shelf.note = err.message().into();
            cx.notify();
            return;
        }
        if self.active().profile.as_deref() != Some(id) || self.panel.is_some() {
            return;
        }
        let Some(profile) = self.shelf.store.read().profile(id).ok().cloned() else {
            return;
        };
        self.collapsed_groups
            .remove(profile.address.folder.as_deref().unwrap_or(""));
        self.active_mut().collapsed = false;
        if self.active().live() {
            self.home = false;
            self.restore_focus(w, cx);
            cx.notify();
            return;
        }
        if self.active().handshake.is_some() {
            return;
        }
        self.home = false;
        self.shelf.note.clear();
        let missing = !profile.address.username.is_empty()
            && !profile.remembered()
            && !profile.address.needs_http_consent();
        let ws = self.active_mut();
        ws.form = true;
        ws.load_address(&profile.address, w, cx);
        ws.remember_password = profile.remembered();
        if missing {
            ws.form_mode = FormMode::Password;
            ws.password.update(cx, |e, cx| e.focus(w, cx));
        } else {
            ws.form_mode = FormMode::Opening;
            self.connect(w, cx);
            if self.active().handshake.is_none() {
                self.active_mut().form_mode = FormMode::Retry;
            }
        }
        cx.notify();
    }

    /// Resolve menu actions against the clicked identity. A protected transfer
    /// can veto activation; in that case leave the foreground session alone.
    fn profile_action(
        &mut self,
        id: Option<&str>,
        session: Option<usize>,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing(w, cx) || self.confirm.is_some() || self.panel.is_some() {
            return;
        }
        let origin = self.form_origin();
        if let Some(session) = session {
            self.activate_connection(session, w, cx);
            if self.active().id != session || self.active().profile.as_deref() != id {
                return;
            }
        } else if let Some(id) = id {
            match action {
                Action::Open => {
                    self.open_saved(id, w, cx);
                    return;
                }
                Action::Edit => {
                    if let Err(e) = self.load_profile_form(id, true, w, cx) {
                        self.shelf.note = e.message().into();
                        return;
                    }
                    if self.active().profile.as_deref() != Some(id) {
                        return;
                    }
                }
                _ => return,
            }
        } else {
            return;
        }
        match action {
            Action::Open if self.active().read_revoked => {
                self.reconnect_session(self.active().id, w, cx);
            }
            Action::Open => {
                if let Some(id) = id {
                    self.open_saved(id, w, cx);
                }
            }
            Action::Edit => {
                if let Some(profile) = id
                    .and_then(|id| self.shelf.store.read().profile(id).ok())
                    .cloned()
                {
                    if self.active().handshake.is_some()
                        || self.active().transferring()
                        || self.running().is_some()
                    {
                        self.shelf.note = "请先等待当前操作完成或停止后再修改连接。".into();
                        return;
                    }
                    self.active_mut().load_address(&profile.address, w, cx);
                    self.active_mut().remember_password = profile.remembered();
                    if session.is_some() && self.active().endpoint_at_connect.is_none() {
                        self.track_form(origin, false);
                    }
                }
                self.settings(w, cx)
            }
            Action::Transfer if self.active().live() => self.open_panel(Page::Transfer, w, cx),
            Action::Close => self.request_disconnect(w, cx),
            _ => {}
        }
    }

    pub(super) fn connection_menu(
        &mut self,
        id: Option<String>,
        session: Option<usize>,
        point: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.confirm.is_some() || self.panel.is_some() || self.composing(w, cx) {
            return;
        }
        let owner = self.spaces.iter().find(|ws| Some(ws.id) == session);
        let live = owner.is_some_and(Workspace::live);
        let revoked = owner.is_some_and(|ws| ws.read_revoked);
        let item = |label: &'static str, action| {
            let key = id.clone();
            Choice::new(label, move |s, w, cx| {
                s.profile_action(key.as_deref(), session, action, w, cx)
            })
        };
        let mut choices = Vec::new();
        if revoked {
            choices.push(item("重新连接", Action::Open));
        } else if !live && id.is_some() {
            choices.push(item("打开连接", Action::Open));
        }
        choices.push(item("连接设置", Action::Edit));
        choices.push(item("导入导出", Action::Transfer).enabled(live));
        if live || revoked || (session.is_some() && self.spaces.len() > 1) {
            choices.push(Choice::divider());
            choices.push(item(
                if live { "关闭连接" } else { "关闭会话" },
                Action::Close,
            ));
        }
        self.choices(Bounds::new(point, Size::default()), 156., choices, cx);
    }

    pub(super) fn sidebar_toggle(&self, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let hidden = self.active().hide_left;
        let label = if hidden {
            "展开侧栏"
        } else {
            "收起侧栏"
        };
        p.button("toggle-tree")
            .track_focus(&self.sidebar_focus)
            .aria_label(label)
            .tooltip(full_name(label.into()))
            .w(px(26.))
            .h(px(26.))
            .px_0()
            .justify_center()
            .child(I::PanelLeft)
            .on_click(cx.listener(|s, _, w, cx| {
                if s.composing(w, cx) {
                    return;
                }
                let hide_left = !s.active().hide_left;
                for ws in &mut s.spaces {
                    ws.hide_left = hide_left;
                }
                if hide_left && s.active().search.focus_handle(cx).is_focused(w) {
                    s.sidebar_focus.focus(w, cx);
                }
                let prior = s.shelf.store.read().geometry;
                s.persist_geometry(Geometry { hide_left, ..prior }, cx);
                cx.notify();
            }))
    }
}
