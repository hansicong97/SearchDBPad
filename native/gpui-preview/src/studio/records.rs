use super::*;

impl Workbench {
    pub(super) fn update_profile(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        let p = self.panel();
        let name = val(&p.principal, cx);
        if p.remember && self.active().endpoint(cx).needs_http_consent() {
            self.panel_error("远程 Basic 请改用 HTTPS。此地址不允许保存密码。", cx);
            return;
        }
        match self.save_profile(&name, p.folder.clone(), p.remember, p.forget, cx) {
            Ok(Some((new_id, old))) => {
                let ws = self.active_mut();
                ws.clear_password(w, cx);
                ws.basic = !old.username.is_empty();
                ws.alias.update(cx, |e, cx| e.set_value(old.name, w, cx));
                ws.user.update(cx, |e, cx| e.set_value(old.username, w, cx));
                ws.set_address(&old.url, w, cx);
                if let Err(error) = self.load_profile(&new_id, w, cx) {
                    self.shelf.warning = error.message().to_owned();
                } else {
                    self.shelf.note = "已另存并打开新连接，原凭据和草稿仍归原连接所有".into();
                }
                cx.notify();
            }
            Ok(None) => {
                self.active()
                    .alias
                    .update(cx, |e, cx| e.set_value(name, w, cx));
                if self.panel().forget || self.panel().remember {
                    self.active_mut().clear_password(w, cx);
                }
                let panel = self.panel_mut();
                panel.remember = false;
                panel.forget = false;
                self.message("连接已保存到本机账户。打开记录后仍需手动连接。", cx);
            }
            Err(e) => self.panel_error(e.message(), cx),
        }
    }
    pub(super) fn save_group(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let name = val(&self.panel().field, cx);
        let parent = self.panel().folder.clone();
        let editing = self.panel().editing.as_ref().map(|(id, _)| id.clone());
        let result = self
            .shelf
            .store
            .transaction(|db| db.save_folder(editing.as_deref(), &name, parent.as_deref()));
        match result {
            Ok(id) => {
                self.panel_mut().editing = None;
                self.panel_mut().folder = Some(id);
                set(&self.panel().field, "", w, cx);
                self.message("分组已保存", cx)
            }
            Err(e) => self.panel_error(e.message(), cx),
        }
    }
    pub(super) fn erase(&mut self, item: Erase, w: &mut Window, cx: &mut Context<Self>) {
        let db = self.shelf.store.read();
        let (title, detail) = match &item {
            Erase::Folder(id) => {
                if db
                    .profiles
                    .iter()
                    .any(|p| p.address.folder.as_ref() == Some(id))
                    || db.folders.iter().any(|f| f.parent.as_ref() == Some(id))
                {
                    self.panel_error("分组非空。请先移动其中的连接和子分组。", cx);
                    return;
                }
                ("删除空分组", db.breadcrumb(Some(id)))
            }
            Erase::Profile(id) => {
                if self.spaces.iter().any(|s| s.profile.as_ref() == Some(id)) {
                    self.panel_error("连接已在工作台打开。请先关闭该连接，再删除本地记录。", cx);
                    return;
                }
                let Ok(p) = db.profile(id) else { return };
                (
                    "删除本地连接",
                    format!(
                        "{}   {}\n同时删除其本地凭据、{} 个草稿、{} 条历史与 {} 个收藏。服务端不受影响。",
                        p.address.name,
                        p.address.url,
                        db.drafts(id).len(),
                        db.history(id).count(),
                        db.favorites(id).filter(|f| &f.owner == id).count()
                    ),
                )
            }
            Erase::Displayed(owner, ids) => {
                let Ok(profile) = db.profile(owner) else {
                    return;
                };
                let target = if self.panel().target_only {
                    self.tab().target.as_str()
                } else {
                    "全部目标"
                };
                let method = match self.panel().from_form {
                    Some(true) => "条件查询",
                    Some(false) => "手写查询",
                    None => "全部方式",
                };
                (
                    "删除本页历史",
                    format!(
                        "连接 {}  ·  {target}  ·  {method}\n仅删除当前列表中选出的 {} 条历史记录，其他记录和草稿会保留。此操作无法撤销。",
                        profile.address.name,
                        ids.len()
                    ),
                )
            }
            Erase::History(id) => (
                "清空查询历史",
                format!(
                    "删除本连接全部目标的 {} 条历史，包含筛选范围之外的记录。此操作无法撤销。",
                    db.history(id).count()
                ),
            ),
            Erase::Drafts(id) => (
                "清除草稿并关闭自动保存",
                format!(
                    "删除此连接的 {} 个本地草稿，保留打开的查询标签。",
                    db.drafts(id).len()
                ),
            ),
            Erase::Favorite(owner, id) => (
                "移除收藏",
                db.favorites(owner)
                    .find(|f| &f.id == id)
                    .map_or(String::new(), |f| f.text.title.clone()),
            ),
            Erase::Entry(owner, id) => (
                "删除历史记录",
                db.history(owner)
                    .find(|e| &e.id == id)
                    .map_or(String::new(), |e| {
                        format!("{}  ·  {}", e.text.target, e.when())
                    }),
            ),
        };
        let rev = self.shelf.store.revision();
        self.panel_mut()
            .prompt(Confirm::Remove(item, rev), title, detail, "", w, cx);
    }
    pub(super) fn remove_local(
        &mut self,
        item: Erase,
        revision: u64,
        cx: &mut Context<Self>,
    ) -> Local<&'static str> {
        if self.shelf.store.revision() != revision {
            return Err(Failure::Changed);
        }
        let clearing = matches!(&item,Erase::Drafts(id) if self.owner(cx)==Some(id.as_str()));
        self.shelf.store.transaction(|db| {
            match item {
                Erase::Profile(id) => db.remove_profile(&id)?,
                Erase::Folder(id) => db.remove_folder(&id)?,
                Erase::History(id) => db.clear_history(&id, None),
                Erase::Displayed(owner, ids) => {
                    db.remove_history(&owner, &ids)?;
                }
                Erase::Drafts(id) => {
                    db.clear_drafts(&id);
                    let mut prefs = db.profile(&id)?.prefs;
                    prefs.drafts = false;
                    db.configure(&id, prefs)?;
                }
                Erase::Entry(owner, id) => db.clear_history(&owner, Some(&id)),
                Erase::Favorite(owner, id) => db.forget_favorite(&owner, &id),
            }
            Ok(())
        })?;
        if clearing {
            self.active_mut().draft_warning.clear();
            self.active_mut().draft_session = Default::default();
        }
        self.panel_mut().editing = None;
        if self
            .panel()
            .folder
            .as_ref()
            .is_some_and(|f| self.shelf.store.read().folder(f).is_err())
        {
            self.panel_mut().folder = None;
        }
        cx.notify();
        Ok("已删除所选本地记录")
    }
    pub(super) fn preferences(&mut self, drafts: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.owner(cx).map(str::to_owned) else {
            self.panel_error("请先保存此连接", cx);
            return;
        };
        let Ok(profile) = self.shelf.store.read().profile(&owner) else {
            return;
        };
        let mut preferences = profile.prefs;
        let stored = self.shelf.store.read().drafts(&owner).len();
        if drafts && !preferences.drafts && stored > 0 {
            let reuse = self.active().unused_form(cx);
            let action = if reuse {
                "用原草稿恢复当前的空白页和上次选中的标签。"
            } else {
                "保留当前标签，缺少的草稿将补到标签末尾。"
            };
            let detail = format!(
                "连接「{}」已有 {stored} 个保留草稿。{action}\n不会连接服务器或执行查询。取消将保留原草稿并继续关闭自动保存。",
                profile.address.name
            );
            let revision = self.shelf.store.revision();
            self.panel_mut().prompt(
                Confirm::Resume {
                    owner,
                    revision,
                    reuse,
                },
                "恢复草稿并开启自动保存？",
                detail,
                "",
                w,
                cx,
            );
            return;
        }
        if drafts {
            preferences.drafts = !preferences.drafts;
        } else {
            preferences.history = match preferences.history {
                History::Off => History::Summary,
                History::Summary => History::Full,
                History::Full => History::Off,
            };
        }
        self.collect_drafts(cx);
        match self
            .shelf
            .store
            .transaction(|db| db.configure(&owner, preferences))
        {
            Ok(()) => {
                if drafts {
                    self.active_mut().draft_warning.clear();
                    self.active_mut().draft_session = Default::default();
                }
                if drafts && preferences.drafts {
                    self.edited(self.active().id, cx);
                }
                self.message("偏好已更新。关闭记录会保留旧内容，清除需单独确认。", cx)
            }
            Err(e) => self.panel_error(e.message(), cx),
        }
    }
    pub(super) fn save_favorite(&mut self, cx: &mut Context<Self>) {
        if self.tab().browse.is_some() || self.tab().favorites {
            self.panel_error("请先在独立查询标签中打开，再收藏", cx);
            return;
        }
        let title = val(&self.panel().principal, cx);
        let owner = self.owner(cx).unwrap_or("").to_owned();
        if self.active().engine == 2 && owner.is_empty() {
            self.panel_error("Solr 收藏需先保存当前连接", cx);
            return;
        }
        let source = self.tab().text(cx, false);
        let text = Text { title, ..source };
        let (existing, owner) = self
            .panel()
            .editing
            .clone()
            .map_or((None, owner), |(id, owner)| (Some(id), owner));
        let result = self
            .shelf
            .store
            .transaction(|db| db.favorite(&owner, existing.as_deref(), text));
        match result {
            Ok(_) => {
                self.panel_mut().editing = None;
                self.panel_mut().view = View::Favorites;
                self.message(
                    "已保存当前查询和目标。打开收藏会新建标签，不会自动执行。",
                    cx,
                )
            }
            Err(e) => self.panel_error(e.message(), cx),
        }
    }
    pub(super) fn rename(&mut self, cx: &mut Context<Self>) {
        let name = val(&self.panel().field, cx);
        if name.chars().count() > 64 || store::sensitive(&name) {
            self.panel_error("标签名称最多 64 个字符，不能包含凭据", cx);
            return;
        }
        self.tab_mut().title = name;
        self.edited(self.active().id, cx);
        self.message("当前标签已重命名", cx);
    }
    pub(super) fn use_record(&mut self, text: Text, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        if let Ok(Some(t)) = query::template::Template::read(&text.body) {
            self.open_template(text, t, w, cx);
        } else {
            self.apply_text(text, w, cx)
        }
    }
    pub(super) fn see_record(&mut self, text: &Text, cx: &mut Context<Self>) {
        let body = serde_json::from_str::<Value>(&text.body)
            .unwrap_or_else(|_| Value::from(text.body.clone()));
        self.panel_mut()
            .show(json!({"目标":text.target,"名称":text.title,"查询":body}));
        cx.notify();
    }
    pub(super) fn copy_backup(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Local<&'static str> {
        let source = self.panel_mut().backup.take().ok_or(Failure::Changed)?;
        let reenter = source.counts.reenter > 0;
        self.shelf.undo = Some(self.shelf.store.copy_preview(source)?);
        self.restore_preferences(w, cx);
        self.panel_mut().result = None;
        Ok(if reenter {
            "已应用清单中的变更，请重新输入凭据。下一次配置变更前可以撤销。"
        } else {
            "已应用清单中的变更。下一次配置变更前可以撤销。"
        })
    }
    pub(super) fn undo_backup(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Local<&'static str> {
        let undo = self.shelf.undo.as_ref().ok_or(Failure::Changed)?;
        self.shelf.store.undo_copy(undo)?;
        self.shelf.undo = None;
        let db = self.shelf.store.read();
        for s in &mut self.spaces {
            if s.profile
                .as_deref()
                .is_some_and(|id| db.profile(id).is_err())
            {
                s.profile = None;
                s.readonly();
            }
        }
        self.restore_preferences(w, cx);
        Ok("已撤销上次复制，原文件未修改")
    }
    fn restore_preferences(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let db = self.shelf.store.read();
        let sizes = db.geometry.normalized();
        let theme = db.theme as usize;
        self.display = db.display;
        self.layout = Layout::from_geometry(sizes, theme);
        for space in &mut self.spaces {
            space.hide_left = sizes.hide_left;
            space.hide_right = sizes.hide_right;
        }
        self.apply_theme(theme, w, cx);
    }
    fn sample_now(&self, cx: &App) -> Option<Sample> {
        let tab = self.tab();
        if tab.state != Status::Success {
            return None;
        }
        let mut s = Sample::from_response_ids(
            tab.target.clone(),
            tab.editor.read(cx).value().to_string(),
            tab.grid.payload(),
            self.active().engine == 2,
            |i, _| tab.grid.stable_id(i),
        );
        s.at = tab.sample_time.clone()?;
        if tab.grid.facts.untracked {
            s.relation = "untracked".into();
        }
        Some(s)
    }
    pub(super) fn show_comparison(&mut self, cx: &mut Context<Self>) {
        if let Some(a) = self.tab().pinned.as_ref()
            && let Some(b) = self.sample_now(cx)
        {
            match a.compare(&b) {
                Ok(diff) => {
                    self.panel_mut().show(diff.clone());
                    self.panel_mut().difference = Some(diff);
                }
                Err(e) => self.panel_error(e.message(), cx),
            }
        }
    }
    pub(super) fn pin(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.sample_now(cx) else {
            return;
        };
        self.tab_mut().pinned = Some(snapshot);
        self.panel_mut().difference = None;
        self.panel_mut().result = None;
        self.message(
            "结果 A 已固定。返回工作台，在当前标签修改条件并运行 B。",
            cx,
        )
    }
    pub(super) fn builder(&self, sort: Option<bool>, cx: &App) -> Local<String> {
        let p = self.panel();
        let solr = self.active().engine == 2;
        let field = val(&p.principal, cx);
        if let Some(desc) = sort {
            return query::sort_by(&self.tab().editor.read(cx).value(), solr, &field, desc);
        }
        if solr {
            query::solr(
                &field,
                &p.editor.read(cx).value(),
                &val(&p.aux, cx),
                &val(&p.field, cx),
                &val(&p.count, cx),
            )
        } else {
            let size = val(&p.count, cx)
                .parse::<u64>()
                .map_err(|_| Failure::Invalid)?;
            let raw = query::simple(
                &field,
                query::OPERATORS[p.operator],
                &p.field.read(cx).value(),
            )?;
            query::page(&raw, false, 0, Some(size))
        }
    }
    pub(super) fn build_query(
        &mut self,
        sort: Option<bool>,
        apply: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = match self.builder(sort, cx) {
            Ok(t) => t,
            Err(e) => {
                self.panel_error(e.message(), cx);
                return;
            }
        };
        if apply {
            let record = Text {
                title: "条件查询".into(),
                target: self.tab().target.clone(),
                body: text,
                active: true,
                from_form: sort.is_none(),
                ..Text::default()
            };
            self.use_record(record, w, cx);
        } else {
            self.panel_mut()
                .show(query::body(&text).unwrap_or_default());
            self.message("已生成请求。可以检查参数后在新标签打开。", cx);
        }
    }
    pub(in crate::studio) fn resize_page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(size) = val(&self.panel().count, cx)
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=10000).contains(n))
        else {
            self.panel_error("输入 1 至 10,000 的每页条数", cx);
            return;
        };
        if !self.can_run() || self.tab().state != Status::Success || !self.tab().grid.page.ordinary
        {
            self.panel_error("请先取得完整、可分页的查询结果。", cx);
            return;
        }
        self.close_panel(w, cx);
        self.paging(0, Some(size), w, cx)
    }
}
impl Workbench {
    pub(crate) fn paging(
        &mut self,
        by: i8,
        size: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_run()
            || self.composing(w, cx)
            || self.panel.is_some()
            || self.tab().state != Status::Success
            || !self.tab().grid.page.ordinary
            || (by < 0 && !self.tab().grid.page.previous)
            || (by > 0 && !self.tab().grid.page.next)
            || size.is_some_and(|n| !(1..=10_000).contains(&n))
        {
            return;
        }
        let text = if let Some(b) = &self.tab().browse {
            let Some(body) = b.submitted.clone() else {
                return;
            };
            body
        } else {
            self.tab().editor.read(cx).value()
        };
        match query::page(&text, self.active().engine == 2, by, size) {
            Ok(next) => {
                if let Some(b) = &self.tab().browse {
                    self.page_browse(next, size.unwrap_or(b.page), w, cx);
                    return;
                }
                let from_form = self.tab().is_generated(cx);
                self.tab()
                    .editor
                    .update(cx, |e, cx| e.set_value(next, w, cx));
                if from_form {
                    self.tab_mut().generated = Some(self.tab().editor.read(cx).value());
                }
                self.edited(self.active().id, cx);
                self.run(w, cx);
            }
            Err(_) => {
                self.shelf.note = "无法翻页。请检查分页参数或 search_after。".into();
                cx.notify();
            }
        }
    }
}
