//! Search and restricted catalogs stay under the owning connection.
//! A temporary session is visible here without creating a saved profile.
use super::*;
use searchdbpad_desktop::store::Address;
use std::collections::HashMap;

// Folder IDs cannot contain control characters. The empty key means ungrouped.
const TEMPORARY: &str = "\0temporary";

struct Node<'a> {
    key: Option<&'a str>,
    session: Option<&'a Workspace>,
    address: &'a Address,
    index: usize,
}

impl Workbench {
    fn tree_node(
        &self,
        node: &Node<'_>,
        expanded: bool,
        duplicate: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let address = node.address;
        let id = node.key.map(str::to_owned);
        let session = node.session.map(|ws| ws.id);
        let live = node.session.is_some_and(Workspace::live);
        let revoked = node.session.is_some_and(|ws| ws.read_revoked);
        let current = live && session == Some(self.active().id);
        let menu_key = id.clone();
        let keyboard = id.clone();
        let trigger = Trigger::default();
        row()
            .id(("profile", node.index))
            .relative()
            .child(trigger.track())
            .when(
                self.choices.is_none() && (self.home || !self.active().form),
                |d| d.tooltip(full_name(format!("{}    {}", address.name, address.url))),
            )
            .when(current, |b| b.bg(p.soft).text_color(p.accent))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, ev: &MouseDownEvent, w, cx| {
                    s.connection_menu(menu_key.clone(), session, ev.position, w, cx);
                }),
            )
            .on_key_down(cx.listener(move |s, ev: &KeyDownEvent, w, cx| {
                if ev.keystroke.key == "f10" && ev.keystroke.modifiers.shift {
                    s.connection_menu(
                        keyboard.clone(),
                        session,
                        trigger.bounds().bottom_left(),
                        w,
                        cx,
                    );
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .tab_index(0)
            .focus_visible(move |b| b.bg(p.soft).text_color(p.accent))
            .cursor_pointer()
            .rounded(px(7.))
            .h(px(if duplicate { 50. } else { 32. }))
            .pl(px(16.))
            .pr(px(8.))
            .gap(px(7.))
            .hover(move |s| s.bg(p.soft))
            .child(if expanded {
                I::ChevronDown
            } else {
                I::ChevronRight
            })
            .child(engine(address.engine))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(address.name.clone()))
                    .when(duplicate, |c| {
                        c.child(
                            div()
                                .truncate()
                                .text_ellipsis_middle()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(address.url.clone()),
                        )
                    }),
            )
            .child(
                div()
                    .text_color(if revoked {
                        p.danger
                    } else if live {
                        p.accent
                    } else {
                        p.muted
                    })
                    .child(if revoked {
                        "已失效"
                    } else if live {
                        "●"
                    } else {
                        "○"
                    }),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                if s.confirm.is_some() || s.composing(w, cx) {
                    return;
                }
                if revoked && let Some(session) = session {
                    s.reconnect_session(session, w, cx);
                } else if current {
                    s.active_mut().collapsed = !s.active().collapsed;
                    cx.notify()
                } else if let Some(key) = &id {
                    s.open_saved(key, w, cx)
                } else if let Some(session) = session {
                    s.activate_connection(session, w, cx)
                }
            }))
    }

    fn manual_target(&self, p: Palette, cx: &Context<Self>) -> Div {
        column()
            .pl(px(31.))
            .pr(px(6.))
            .pb(px(5.))
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .child(if self.active().restricted() {
                        "目录权限受限。请在上方输入完整资源名。"
                    } else if self.active().engine == 2 {
                        "输入完整的 Core 或集合名"
                    } else {
                        "可输入别名、逗号分隔的名称或前缀，如 logs-*"
                    }),
            )
            .child(
                p.button("known-resource")
                    .text_color(p.accent)
                    .child(I::Search)
                    .child("按名称只读打开")
                    .on_click(cx.listener(|s, _, w, cx| s.open_known_resource(w, cx))),
            )
    }

    pub(super) fn library_tree<'a>(&'a self, p: Palette, cx: &Context<Self>) -> Div {
        let db = self.shelf.store.read();
        let active = self.active();
        let search = active.search.read(cx).value();
        let query = search.trim();
        let q = query.to_lowercase();
        let mut folders: HashMap<&str, Vec<Node<'_>>> = HashMap::new();
        let mut counts = HashMap::new();
        let mut add = |folder: &'a str, node: Node<'a>| {
            *counts.entry(node.address.name.as_str()).or_insert(0usize) += 1;
            folders.entry(folder).or_default().push(node);
        };
        for (index, profile) in db.profiles.iter().enumerate() {
            add(
                profile.address.folder.as_deref().unwrap_or_default(),
                Node {
                    key: Some(&profile.id),
                    session: self
                        .spaces
                        .iter()
                        .find(|ws| ws.profile.as_ref() == Some(&profile.id)),
                    address: &profile.address,
                    index,
                },
            );
        }
        for ws in &self.spaces {
            if ws.profile.is_none()
                && (ws.live() || ws.read_revoked)
                && let Some(address) = &ws.endpoint_at_connect
            {
                add(
                    TEMPORARY,
                    Node {
                        key: None,
                        session: Some(ws),
                        address,
                        index: db.profiles.len() + ws.id,
                    },
                );
            }
        }

        let mut list = div()
            .id("profiles")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(8.));
        let mut matched = false;
        for (group, (key, label)) in db
            .folders
            .iter()
            .map(|f| (f.id.as_str(), f.name.as_str()))
            .chain([("", "未分组"), (TEMPORARY, "临时连接")])
            .enumerate()
        {
            let Some(nodes) = folders.get(key) else {
                continue;
            };
            let mut heading = false;
            let closed = q.is_empty() && self.collapsed_groups.contains(key);
            let folder_hit = q.is_empty() || label.to_lowercase().contains(&q);
            for node in nodes {
                let current = active.live() && node.session.is_some_and(|ws| ws.id == active.id);
                let hit = folder_hit
                    || node.address.name.to_lowercase().contains(&q)
                    || node.address.url.to_lowercase().contains(&q);
                if !hit && !current {
                    continue;
                }
                matched |= hit;
                if !heading {
                    let key = key.to_owned();
                    list = list.child(
                        row()
                            .id(("profile-group", group))
                            .cursor_pointer()
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if !s.collapsed_groups.remove(&key) {
                                    s.collapsed_groups.insert(key.clone());
                                }
                                cx.notify();
                            }))
                            .h(px(34.))
                            .gap(px(7.))
                            .mt(px(7.))
                            .text_color(p.muted)
                            .child(if closed {
                                I::ChevronRight
                            } else {
                                I::ChevronDown
                            })
                            .child(asset!("Folder", 16.))
                            .child(div().truncate().child(label.to_owned())),
                    );
                    heading = true;
                }
                if closed {
                    continue;
                }
                let expanded = current && (!active.collapsed || !q.is_empty());
                list = list.child(self.tree_node(
                    node,
                    expanded,
                    counts[node.address.name.as_str()] > 1,
                    p,
                    cx,
                ));
                if !expanded {
                    continue;
                }
                let names =
                    Matches::matching(&active.catalog, if hit { "" } else { query }, |name, q| {
                        name.to_lowercase().contains(q)
                    });
                matched |= names.len > 0;
                if active.restricted()
                    || (!q.is_empty() && !hit && !active.catalog.iter().any(|n| n == query))
                {
                    list = list.child(self.manual_target(p, cx));
                }
                if names.len > 0 {
                    let height = ((names.len + usize::from(active.expanded_name.is_some())) as f32
                        * 33.)
                        .min(380.);
                    list = list.child(self.resource_list(names, p, cx).flex_none().h(px(height)));
                } else if !active.restricted() && active.catalog.is_empty() && q.is_empty() {
                    list = list.child(hint("当前没有可列出的资源", p));
                }
            }
        }
        if !q.is_empty() {
            for (idx, f) in db
                .profiles
                .iter()
                .flat_map(|a| db.favorites(&a.id).filter(|f| !f.owner.is_empty()))
                .chain(db.favorites(""))
                .enumerate()
                .filter(|(_, f)| f.text.title.to_lowercase().contains(&q))
            {
                matched = true;
                let key = f.owner.clone();
                let favorite = f.id.clone();
                let owner = db
                    .profile(&key)
                    .map_or("共享", |profile| &profile.address.name);
                list = list.child(
                    row()
                        .id(("tree-query", idx))
                        .tab_index(0)
                        .cursor_pointer()
                        .h(px(34.))
                        .gap(px(6.))
                        .px(px(8.))
                        .rounded(px(5.))
                        .tooltip(full_name(format!("{owner}    {}", f.text.target)))
                        .hover(move |b| b.bg(p.soft))
                        .focus_visible(move |b| b.bg(p.soft))
                        .child(I::Star)
                        .child(div().truncate().child(f.text.title.clone()))
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.open_favorite(&key, &favorite, w, cx)),
                        ),
                );
            }
            if !matched && !active.restricted() {
                list = list.child(hint("未找到匹配的连接、资源或收藏", p)).child(
                    p.button("clear-search")
                        .text_color(p.accent)
                        .child("清除搜索")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.active().search.update(cx, |e, cx| {
                                e.set_value("", w, cx);
                                e.focus(w, cx)
                            })
                        })),
                );
            }
        }
        column()
            .bg(p.sidebar)
            .h_full()
            .flex_none()
            .child(self.tree_head(p, cx))
            .child(list)
    }

    pub(super) fn open_favorite(
        &mut self,
        key: &str,
        favorite: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.confirm.is_some() || self.composing(w, cx) {
            return;
        }
        let Some(text) = self
            .shelf
            .store
            .read()
            .favorites(key)
            .find(|f| f.id == favorite && f.owner == key)
            .map(|f| f.text.clone())
        else {
            return;
        };
        if !key.is_empty() {
            self.open_saved(key, w, cx);
            if self.active().profile.as_deref() != Some(key) {
                return;
            }
        }
        self.home = false;
        if self.active().live() {
            self.apply_text(text, w, cx)
        } else {
            self.add_tab(w, cx);
            self.tab_mut().load_text(text.clone(), w, cx);
            self.tab_mut().target = text.target;
            if self.active().form_mode == FormMode::Password {
                self.active().password.update(cx, |e, cx| e.focus(w, cx));
            }
            self.shelf.note = "连接后请核对目标并手动运行".into();
            cx.notify()
        }
    }
}
