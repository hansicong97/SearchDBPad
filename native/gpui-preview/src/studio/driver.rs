//! Geometry and fixture input for the separate desktop test executable only.
//! Dispatch actual button clicks through the test window. The command channel
//! has no command to grant access, submit a write or confirm a prompt.
use super::*;
use std::{cell::RefCell, collections::BTreeMap, env};

thread_local! {
    static ENABLED: bool = env::var("SDBP_GP_MODE").as_deref() == Ok("workbench");
    static GEOMETRY: RefCell<BTreeMap<String, [f32;4]>> = const { RefCell::new(BTreeMap::new()) };
}

pub(crate) fn clear() {
    if ENABLED.with(|b| *b) {
        GEOMETRY.with_borrow_mut(BTreeMap::clear)
    }
}

pub(crate) fn mark(node: Stateful<Div>, id: &ElementId) -> Stateful<Div> {
    if !ENABLED.with(|b| *b) {
        return node;
    }
    let name = id.to_string();
    node.relative().child(
        gpui::canvas(
            move |b, _, _| {
                GEOMETRY.with_borrow_mut(|m| {
                    m.insert(
                        name,
                        [
                            b.origin.x.into(),
                            b.origin.y.into(),
                            b.size.width.into(),
                            b.size.height.into(),
                        ],
                    );
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

impl Workbench {
    pub(crate) fn studio_state(&self, w: &Window, cx: &App) -> Value {
        if !ENABLED.with(|b| *b) {
            return Value::Null;
        }
        let db = self.shelf.store.read();
        let p = self.panel.as_ref();
        let id = self.owner(cx).unwrap_or_default();
        let prefs = db.profile(id).ok().map(|p| p.prefs);
        let mut v = json!({
            "exit":self.exit.is_some(),
            "tested":self.active().test_message.starts_with("测试通过"),
            "layout": [self.layout.left.round() as u16, self.layout.right.round() as u16,
                (self.layout.split*1000.).round() as u16],
            "visibility": [!self.active().hide_left, !self.active().hide_right],
            "testing":self.active().testing,
            "page":p.map(|s|s.page as usize),
            "busy":p.is_some_and(Panel::busy),
            "error":p.is_some_and(|s|s.error),
            "status":p.map(|s|s.status.as_str()),
            "result":p.is_some_and(|s|s.result.is_some()),
            "rowCount":p.and_then(|s|s.overview.as_ref()).map(|table| table.rows.len()),
            "operation":p.map(|s|s.work.label()),
            "task": !self.active().last_task.is_empty(),
            "taskStates": self.active().tasks.rows.iter().map(|r|r.phase.title()).collect::<Vec<_>>(),
            "reviewed":p.is_some_and(|s|s.reviewed.is_some()),
            "loaded":p.is_some_and(|s|s.revision.is_some()),
            "prompt":p.is_some_and(|s|s.prompt.is_some()),
            "write":self.active().writes_enabled(),
            "saved":!id.is_empty(),
            "separate":self.changed_address(cx).is_some(),
            "remembered":db.profile(id).is_ok_and(|p|p.remembered()),
            "restricted":self.active().restricted(),
            "profiles":db.profiles.len(),"groups":db.folders.len(),
            "protected":self.shelf.store.persistent(),
            "favorites":db.favorites(id).count(),
            "drafts":db.drafts(id).len(),
            "history":db.history(id).count(),
            "allHistory":db.profiles.iter().map(|p|db.history(&p.id).count()).sum::<usize>(),
            "allDrafts":db.profiles.iter().map(|p|db.drafts(&p.id).len()).sum::<usize>(),
            "formHistory":db.history(id).filter(|entry|entry.text.from_form).count(),
            "formDrafts":db.drafts(id).iter().filter(|r|r.condition.is_some()).count(),
            "fromForm":self.tab().is_generated(cx),
            "unsentQuery":self.tab().pending_condition(cx).is_some(),
            "historyMode":prefs.map(|p|p.history as usize),
            "autosave":prefs.map(|p|p.drafts),
            "dirty":self.shelf.dirty,
            "pinned":self.tab().pinned.is_some(),
            "renamed":!self.tab().title.is_empty(),
            "width": f32::from(w.viewport_size().width),
            "height": f32::from(w.viewport_size().height),
        });
        let search = &self.active().search;
        v["draftWarning"] = json!(!self.active().draft_warning.is_empty());
        v["locatedTarget"] = json!(
            self.active().live()
                && !self.tab().target.is_empty()
                && search.focus_handle(cx).is_focused(w)
                && search.read(cx).value().as_ref() == self.tab().target
                && search.read(cx).selected_range() == (0..self.tab().target.len())
        );
        v["authority"] = json!(
            self.active()
                .authority
                .as_ref()
                .map(|cert| &cert.fingerprint)
        );
        v["fileTask"] = json!({
            "detached":self.active().transfer.is_some(),
            "transferring":self.active().transferring(),
            "importing":self.active().importing(),
            "fileBusyCount":self.spaces.iter().filter(|w|w.transferring()).count(),
            "fileDoneCount":self.spaces.iter().filter(|w|w.transfer.is_some()&&!w.transferring()).count(),
        });
        v["columns"] = json!(
            self.tab()
                .grid
                .options()
                .take(32)
                .map(|(k, on, pin, w)| json!([k, on, pin, w]))
                .collect::<Vec<_>>()
        );
        let page = &self.tab().grid.page;
        v["originalViews"] = json!(self.tab().grid.original_views());
        v["paging"] = json!([page.previous, page.next]);
        v["frozen"] = json!(self.tab().grid.frozen().map(|(k, _)| k).collect::<Vec<_>>());
        v["across"] = json!(self.tab().grid.across());
        v["buttons"] = GEOMETRY.with_borrow(|m| json!(m));
        v
    }
    pub(crate) fn studio_input(&mut self, v: &Value, w: &mut Window, cx: &mut Context<Self>) {
        if !ENABLED.with(|b| *b) {
            return;
        }
        if self.panel.is_none()
            && self.active().live()
            && let Some(name) = v["resource"].as_str()
        {
            self.active()
                .search
                .update(cx, |e, cx| e.set_value(name.to_owned(), w, cx));
            return;
        }
        if self.panel.is_none()
            && let Some(n) = v["horizontal"].as_u64()
        {
            self.tab().grid.move_across(n.min(10000) as f32);
            return;
        }
        let Some(p) = self.panel.as_ref().filter(|p| !p.busy()) else {
            return;
        };
        if let Some(args) = v["params"].as_array()
            && let Some(fields) = p.parameters.as_ref()
        {
            for (arg, field) in args.iter().zip(&fields.fields) {
                if let Some(val) = arg.as_str() {
                    set(field, val, w, cx);
                }
            }
            return;
        }
        if let Some(key) = v["file"].as_str() {
            let file = match (p.page, p.import, key) {
                (Page::Backup, _, "legacy" | "legacy-set") => "legacy.json",
                (Page::Backup, _, "legacy-orphan") => "workbench.json",
                (Page::Backup, _, "archive-save" | "archive-open") => "fixture.sdbpad",
                (Page::Backup, _, "archive-invalid") => "invalid.sdbpad",
                (Page::Transfer, true, "import") => "input.json",
                (Page::Transfer, true, "bad") => "bad.json",
                (Page::Transfer, true, "csv") => "input.csv",
                (Page::Transfer, false, "export") => "export.json",
                (Page::Transfer, false, "tray") => "tray.json",
                (Page::Transfer, false, "csv") => "export.csv",
                _ => return,
            };
            if p.prompt.is_some() {
                return;
            }
            let dir = PathBuf::from(env::var_os("SDBP_GP_DIR").unwrap());
            let Some(run) = env::var_os("SDBP_FIXTURE_DIR") else {
                return;
            };
            if dir.parent() == Some(std::path::Path::new(&run))
                && dir.file_name().is_some_and(|n| n == "gp-1")
            {
                let id = p.id;
                self.panel_mut().saving_backup = key == "archive-save";
                if key == "legacy-set" {
                    let paths = [file, "workbench.json", "favorites.json", "appearance.json"]
                        .map(|f| dir.join(f));
                    self.picked_files(id, paths.to_vec(), w, cx);
                } else {
                    self.picked(id, Some(dir.join(file)), w, cx);
                }
            }
            return;
        }
        for (key, e) in [
            ("name", &p.principal),
            ("target", &p.target),
            ("field", &p.field),
            ("aux", &p.aux),
            ("count", &p.count),
            ("filter", &p.filter),
            ("typed", &p.typed),
        ] {
            if (key == "typed") == p.prompt.is_some()
                && let Some(text) = v[key].as_str()
            {
                set(e, text, w, cx);
            }
        }
        if p.prompt.is_none()
            && let Some(body) = v["editor"].as_str()
        {
            p.editor
                .update(cx, |e, cx| e.set_value(body.to_owned(), w, cx));
            if matches!(p.work, Work::Write(_)) {
                self.panel_mut().modified = true;
            }
        }
    }
}
