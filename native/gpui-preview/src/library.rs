//! The window owns a single native library. Workspaces only carry a stable
//! profile id. Credentials are fetched at connect time, never filled on render.
use super::*;
use searchdbpad_desktop::{
    Failure, Result as Local,
    store::{Address, Credential, History, Library, Outcome, Store, Text, Theme as Appearance},
};
use std::{path::PathBuf, time::Duration};

pub(super) const PROFILE_LOADED: &str = "已载入连接，点击「连接」后再读取资源";

pub(super) struct Shelf {
    pub store: Store,
    // Window-local navigation only, never part of the persisted library.
    pub forms: std::collections::HashMap<usize, connections::FormOrigin>,
    pub reconnect: Option<connections::Reconnect>,
    pub warning: String,
    pub note: String,
    pub dirty: bool,
    save_ticket: u64,
    pub panel_sequence: u64,
    pub undo: Option<searchdbpad_desktop::store::legacy::Undo>,
}

// The response belongs to one profile and one authenticated endpoint. Use
// current metadata so a rename or folder move is never undone by a late reply.
pub(super) fn remember_authenticated(
    store: &mut Store,
    id: &str,
    authenticated: &Address,
    password: &str,
) -> Local<()> {
    store.transaction(|db| {
        let current = db.profile(id)?.address.clone();
        if !current.same_server(authenticated) {
            return Err(Failure::Changed);
        }
        db.save_profile(Some(id), current, Credential::Remember(password))?;
        Ok(())
    })
}

fn native_dir() -> Option<PathBuf> {
    #[cfg(feature = "probe")]
    {
        let dir = PathBuf::from(std::env::var_os("SDBP_GP_DIR")?);
        let run = PathBuf::from(std::env::var_os("SDBP_LIVE_DIR")?);
        (dir.is_absolute() && dir.parent() == Some(&run)).then(|| dir.join("protected"))
    }
    #[cfg(not(feature = "probe"))]
    {
        let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        root.is_absolute().then(|| root.join("SearchDBPad.Native"))
    }
}
impl Shelf {
    pub fn new() -> Self {
        let (store, warning) = match native_dir()
            .ok_or(Failure::Io)
            .and_then(|p| Store::open(&p))
        {
            Ok(s) => (s, String::new()),
            Err(e) => (Store::volatile(), format!("临时模式 · {}", e.message())),
        };
        Self {
            store,
            forms: Default::default(),
            reconnect: None,
            warning,
            note: String::new(),
            save_ticket: 0,
            panel_sequence: 0,
            dirty: false,
            undo: None,
        }
    }
}
impl Workspace {
    pub(super) fn unused_form(&self, cx: &App) -> bool {
        if !self.form || self.tabs.len() != 1 {
            return false;
        }
        let tab = &self.tabs[0];
        tab.target.is_empty()
            && tab.title.is_empty()
            && tab.browse.is_none()
            && !tab.favorites
            && !tab.cells.has_changes()
            && tab.pinned.is_none()
            && tab.schema_job.is_none()
            && tab.pending.is_none()
            && tab.pending_condition(cx).is_none()
            && !tab.content_changed(self.engine == 2, cx)
            && !tab.alternate_changed(self.engine == 2, cx)
            && tab.state == Status::Idle
    }
    fn bind_drafts(&mut self, owner: &str) {
        self.draft_session = searchdbpad_desktop::store::DraftSession::restored(
            owner,
            self.tabs
                .iter()
                .filter(|t| t.browse.is_none() && !t.favorites)
                .map(|tab| tab.id),
        );
        self.draft_warning.clear();
    }
    pub fn endpoint(&self, cx: &App) -> Address {
        let name = self.alias.read(cx).value();
        let url = self.service_url(cx).unwrap_or_default();
        Address {
            name: if name.trim().is_empty() {
                url.split_once("://")
                    .and_then(|(_, host)| host.split('/').next())
                    .filter(|host| !host.is_empty() && host.chars().count() <= 100)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("连接 {}", self.id))
            } else {
                name.trim().into()
            },
            engine: self.engine,
            url,
            username: if self.basic {
                self.user.read(cx).value().trim().to_string()
            } else {
                String::new()
            },
            folder: None,
        }
    }
    pub fn connection_id(&self) -> String {
        self.connection["connectionId"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }
    pub fn readonly(&mut self) {
        self.session.read_only();
        self.writable = false;
    }
    pub fn live(&self) -> bool {
        !self.read_revoked && !self.form && !self.connection.is_null() && self.handshake.is_none()
    }
    pub fn restricted(&self) -> bool {
        self.live() && self.connection["restricted"] == true
    }
    pub fn can_read_target(&self, name: &str) -> bool {
        self.live() && self.session.valid_read_target(&self.connection_id(), name)
    }
    pub fn unlisted(&self) -> bool {
        let target = &self.tabs[self.current].target;
        self.live() && !target.is_empty() && !self.catalog.contains(target)
    }
    pub fn writes_enabled(&self) -> bool {
        self.writable && !self.unlisted() && !self.restricted()
    }
    pub fn caps(&self, cap: &str) -> bool {
        self.live() && self.connection["capabilities"][cap] == true
    }
    pub fn matched<'a>(&'a self, library: &Library, cx: &App) -> Option<&'a str> {
        let owner = self.profile.as_deref()?;
        let address = &library.profile(owner).ok()?.address;
        if self.form && !address.same_server(&self.endpoint(cx)) {
            return None;
        }
        Some(owner)
    }
}
impl QueryTab {
    pub fn text(&self, cx: &App, active: bool) -> Text {
        Text {
            title: self.title.clone(),
            target: self.target.clone(),
            body: self.editor.read(cx).value().to_string(),
            active,
            from_form: self.is_generated(cx),
            condition: None,
        }
    }
    pub fn is_generated(&self, cx: &App) -> bool {
        self.generated
            .as_ref()
            .is_some_and(|v| v == &self.editor.read(cx).value())
    }
    pub(super) fn load_text(&mut self, record: Text, w: &mut Window, cx: &mut App) {
        self.title = record.title;
        self.editor
            .update(cx, |e, cx| e.set_value(record.body, w, cx));
        let body = self.editor.read(cx).value();
        self.generated = record.from_form.then(|| body.clone());
        self.condition = record
            .condition
            .and_then(|fields| studio::FormDraft::restore(body, *fields));
    }
    fn draft(&self, cx: &App, active: bool) -> Text {
        Text {
            condition: self.pending_condition(cx).cloned().map(Box::new),
            ..self.text(cx, active)
        }
    }
}

impl Workbench {
    pub(super) fn owner(&self, cx: &App) -> Option<&str> {
        self.active().matched(self.shelf.store.read(), cx)
    }
    pub(super) fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if !self.shelf.store.persistent() {
            return;
        }
        self.shelf.save_ticket += 1;
        let ticket = self.shelf.save_ticket;
        let delay = cx.background_executor().timer(Duration::from_millis(400));
        cx.spawn(async move |this, cx| {
            delay.await;
            let Some(job) = this
                .update(cx, |s, cx| {
                    if ticket != s.shelf.save_ticket {
                        return None;
                    }
                    s.collect_drafts(cx);
                    let shot = s.shelf.store.snapshot()?;
                    Some(s.runtime.spawn_blocking(move || shot.save()))
                })
                .ok()
                .flatten()
            else {
                return;
            };
            let outcome = job.await.unwrap_or(Err(Failure::Io));
            let _ = this.update(cx, |s, cx| {
                if s.shelf.save_ticket == ticket {
                    s.shelf.warning = outcome
                        .err()
                        .map(|e| format!("未保存 · {}", e.message()))
                        .unwrap_or_default();
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn edited(&mut self, space: usize, cx: &mut Context<Self>) {
        let Some(ws) = self.spaces.iter_mut().find(|s| s.id == space) else {
            return;
        };
        let Some(owner) = ws.matched(self.shelf.store.read(), cx) else {
            return;
        };
        if !self
            .shelf
            .store
            .read()
            .profile(owner)
            .is_ok_and(|p| p.prefs.drafts)
        {
            return;
        }
        ws.dirty = true;
        self.shelf.dirty = true;
        self.schedule_save(cx);
    }
    pub(super) fn collect_drafts(&mut self, cx: &App) {
        if !self.shelf.dirty {
            return;
        }
        self.shelf.dirty = false;
        for space in &mut self.spaces {
            if !std::mem::take(&mut space.dirty) {
                continue;
            }
            let Some(owner) = space.profile.as_deref() else {
                continue;
            };
            if !self
                .shelf
                .store
                .read()
                .profile(owner)
                .is_ok_and(|p| p.prefs.drafts)
            {
                continue;
            }
            if space
                .tabs
                .iter()
                .any(|tab| tab.editor.read(cx).is_composing())
            {
                space.dirty = true;
                self.shelf.dirty = true;
                continue;
            }
            let tabs: Vec<_> = space
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| t.browse.is_none() && !t.favorites)
                .map(|(i, t)| (t.id, t.draft(cx, i == space.current)))
                .collect();
            if tabs.is_empty() {
                continue;
            }
            space.draft_warning =
                match space
                    .draft_session
                    .save(self.shelf.store.edit(), owner, tabs)
                {
                    Ok(r) if r.omitted > 0 => format!(
                        "{} 页含敏感标记或超限，未更新。保留 {} 页上次草稿。",
                        r.omitted, r.retained
                    ),
                    Err(Failure::Capacity) => {
                        "草稿未更新，已保留旧版。请检查 100 页或 2 MiB 总上限。".into()
                    }
                    Err(e) => format!("草稿未更新 · {}", e.message()),
                    Ok(_) => String::new(),
                };
        }
    }
    pub(super) fn start_history(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if self.tab().browse.is_some() || self.tab().favorites {
            return None;
        }
        let owner = self.owner(cx)?.to_owned();
        let mode = self.shelf.store.read().profile(&owner).ok()?.prefs.history;
        if mode == History::Off {
            return None;
        }
        let text = if mode == History::Full {
            self.tab().text(cx, false)
        } else {
            Text {
                target: self.tab().target.clone(),
                from_form: self.tab().is_generated(cx),
                ..Default::default()
            }
        };
        let id = self.shelf.store.edit().start(&owner, text)?;
        self.schedule_save(cx);
        Some(id)
    }
    pub(super) fn complete_history(
        &mut self,
        id: &str,
        result: Outcome,
        elapsed: u128,
        hits: Option<searchdbpad_desktop::store::HitSummary>,
        cx: &mut Context<Self>,
    ) {
        self.shelf
            .store
            .edit()
            .finish(id, result, elapsed as u64, hits);
        self.schedule_save(cx);
    }
    pub(super) fn store_appearance(&mut self, cx: &mut Context<Self>) {
        let mode = [Appearance::System, Appearance::Light, Appearance::Dark][self.layout.theme];
        let db = self.shelf.store.read();
        if db.theme != mode || db.display != self.display {
            let db = self.shelf.store.edit();
            db.theme = mode;
            db.display = self.display;
            self.schedule_save(cx);
        }
    }

    // A saved connection owns its drafts, history and credentials. Changing
    // the identity must never reattach any of those to a different endpoint.
    pub(super) fn changed_address(&self, cx: &App) -> Option<&Address> {
        let ws = self.active();
        if !ws.form {
            return None;
        }
        let previous = ws
            .profile
            .as_deref()
            .and_then(|key| self.shelf.store.read().profile(key).ok())
            .map(|p| &p.address)
            .or(ws.endpoint_at_connect.as_ref())?;
        (!previous.same_server(&ws.endpoint(cx))).then_some(previous)
    }

    pub(super) fn save_profile(
        &mut self,
        name: &str,
        folder: Option<String>,
        remember: bool,
        forget: bool,
        cx: &mut Context<Self>,
    ) -> Local<Option<(String, Address)>> {
        if !self.shelf.store.persistent() {
            return Err(Failure::Protection);
        }
        if self.active().handshake.is_some() {
            return Err(Failure::Busy);
        }
        let mut address = self.active().endpoint(cx);
        if self.active().basic && address.username.is_empty() {
            return Err(Failure::Invalid);
        }
        let previous = self.changed_address(cx).cloned();
        address.name = name.to_owned();
        address.folder = folder;
        let parent = self.owner(cx).map(str::to_owned);
        let secret = self.active().password.read(cx).value();
        let credential = if remember {
            Credential::Remember(secret.as_ref())
        } else if forget {
            Credential::Forget
        } else {
            Credential::Keep
        };
        let id = self
            .shelf
            .store
            .transaction(|db| db.save_profile(parent.as_deref(), address, credential))?;
        if let Some(old) = previous {
            return Ok(Some((id, old)));
        }
        self.active_mut().profile = Some(id);
        // Editing an offline profile must not save the form's blank editor
        // over the profile's real drafts.
        if !self.active().unused_form(cx) {
            self.edited(self.active().id, cx);
        }
        Ok(None)
    }

    fn restore_tabs(
        &mut self,
        records: Vec<Text>,
        solr: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Vec<QueryTab>, usize) {
        let mut restored = Vec::new();
        let mut selected = 0;
        for record in records {
            self.next_id += 1;
            let mut tab = QueryTab::new(self.next_id, solr, w, cx);
            tab.target = record.target.clone();
            if record.active {
                selected = restored.len();
            }
            tab.load_text(record, w, cx);
            restored.push(tab);
        }
        (restored, selected)
    }
    pub(super) fn resume_drafts(
        &mut self,
        owner: String,
        revision: u64,
        reuse: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Local<&'static str> {
        if self.shelf.store.revision() != revision
            || self.owner(cx) != Some(&owner)
            || self.active().unused_form(cx) != reuse
            || self.composing(w, cx)
        {
            return Err(Failure::Changed);
        }
        let space = self.active();
        let solr = space.engine == 2;
        let current = if reuse {
            Vec::new()
        } else {
            space
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| t.browse.is_none() && !t.favorites)
                .map(|(i, t)| t.draft(cx, i == space.current))
                .collect()
        };
        // Only publish editors after the entire merged set has been
        // validated and persisted. The prompt never triggers a connection.
        let extra = self
            .shelf
            .store
            .transaction(|db| db.resume_drafts(&owner, current))?;
        let (restored, selected) = self.restore_tabs(extra, solr, w, cx);
        let space = self.active_mut();
        if reuse {
            space.tabs = restored;
            space.current = selected;
        } else {
            space.tabs.extend(restored);
        }
        space.bind_drafts(&owner);
        Ok("已开启自动保存。原草稿与当前标签均已保留，未执行查询。")
    }
    pub(super) fn load_profile(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Local<()> {
        self.load_profile_form(id, false, w, cx)
    }
    pub(super) fn load_profile_form(
        &mut self,
        id: &str,
        settings_only: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Local<()> {
        let profile = self.shelf.store.read().profile(id)?.clone();
        if self.active().importing() {
            return Err(Failure::TransferBusy);
        }
        if let Some(existing) = self
            .spaces
            .iter()
            .find(|s| s.profile.as_deref() == Some(id))
            .map(|s| s.id)
        {
            self.close_panel(w, cx);
            self.activate_connection(existing, w, cx);
            return Ok(());
        }
        let drafts = if !settings_only && profile.prefs.drafts {
            self.shelf.store.read().drafts(id).to_owned()
        } else {
            vec![]
        };
        self.close_panel(w, cx);
        if self.panel.is_some() || self.composing(w, cx) || self.confirm.is_some() {
            return Err(Failure::Busy);
        }
        self.new_form(w, cx);
        let a = &profile.address;
        let (restored, selected) = self.restore_tabs(drafts, a.engine == 2, w, cx);
        let workspace = self.active_mut();
        workspace.profile = Some(id.into());
        workspace.form_mode = FormMode::Retry;
        workspace.remember_password = profile.remembered();
        workspace.load_address(a, w, cx);
        if !restored.is_empty() {
            workspace.tabs = restored;
            workspace.current = selected;
            workspace.bind_drafts(id);
        } else if workspace.engine == 2 {
            workspace.tabs[0].change_language(true, w, cx);
        }
        if !settings_only {
            self.shelf.note = PROFILE_LOADED.into();
        }
        cx.notify();
        Ok(())
    }
    pub(super) fn apply_text(&mut self, record: Text, w: &mut Window, cx: &mut Context<Self>) {
        self.close_panel(w, cx);
        self.add_tab(w, cx);
        let mut record = record;
        if !record.target.is_empty() {
            if self.active().can_read_target(&record.target) {
                self.select(record.target.clone(), w, cx);
            } else {
                let generation = self.active().generation;
                self.tab_mut().bind(String::new(), generation, w, cx);
                record.condition = None;
                self.shelf.note = "记录的查询目标无效，请重新选择".into();
            }
        }
        self.tab_mut().load_text(record, w, cx);
        self.edited(self.active().id, cx);
        cx.notify();
    }
}

impl Workbench {
    pub(super) fn discard_form(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.active().endpoint_at_connect.clone() else {
            return;
        };
        let ws = self.active_mut();
        ws.load_address(&a, w, cx);
        ws.form = false;
    }
}

#[cfg(test)]
mod tests {
    use super::{Address, Credential, Failure, Store, remember_authenticated};

    #[test]
    fn stale_login_cannot_write_to_a_different_or_deleted_profile() {
        let mut store = Store::volatile();
        let address = Address {
            name: "Demo".into(),
            url: "https://example.test:9200".into(),
            username: "reader".into(),
            ..Default::default()
        };
        let id = store
            .edit()
            .save_profile(None, address.clone(), Credential::Keep)
            .unwrap();
        let revision = store.revision();
        for stale in [
            Address {
                username: "another".into(),
                ..address.clone()
            },
            Address {
                url: "https://example.test:9201".into(),
                ..address.clone()
            },
            Address {
                engine: 1,
                ..address.clone()
            },
        ] {
            assert_eq!(
                remember_authenticated(&mut store, &id, &stale, "synthetic"),
                Err(Failure::Changed)
            );
            assert_eq!(store.revision(), revision);
            assert!(!store.read().profile(&id).unwrap().remembered());
        }
        store.edit().remove_profile(&id).unwrap();
        let removed = store.revision();
        assert!(remember_authenticated(&mut store, &id, &address, "synthetic").is_err());
        assert_eq!(store.revision(), removed);
    }

    #[cfg(windows)]
    #[test]
    fn verified_login_preserves_renames_and_updates_only_the_matching_account() {
        let mut store = Store::volatile();
        let address = Address {
            name: "Demo".into(),
            url: "https://example.test".into(),
            username: "reader".into(),
            ..Default::default()
        };
        let id = store
            .edit()
            .save_profile(None, address.clone(), Credential::Keep)
            .unwrap();
        let renamed = Address {
            name: "Renamed".into(),
            ..address.clone()
        };
        store
            .edit()
            .save_profile(Some(&id), renamed, Credential::Keep)
            .unwrap();
        let other = store
            .edit()
            .save_profile(None, address.clone(), Credential::Keep)
            .unwrap();
        remember_authenticated(&mut store, &id, &address, "synthetic").unwrap();
        assert_eq!(store.read().profile(&id).unwrap().address.name, "Renamed");
        assert!(!store.read().profile(&other).unwrap().remembered());
        let revision = store.revision();
        assert!(remember_authenticated(&mut store, &id, &address, "").is_err());
        assert_eq!(store.revision(), revision);
        assert!(
            store
                .read()
                .unlock(&id)
                .unwrap()
                .is_some_and(|v| v.as_str() == "synthetic")
        );
    }
}
