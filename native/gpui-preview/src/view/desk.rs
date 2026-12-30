use super::*;

macro_rules! asset {
    ($name:literal,$size:expr) => {{
        static IMAGE: std::sync::OnceLock<Arc<Image>> = std::sync::OnceLock::new();
        img(IMAGE
            .get_or_init(|| {
                Arc::new(Image::from_bytes(
                    ImageFormat::Svg,
                    include_bytes!(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/resources/",
                        $name,
                        ".svg"
                    ))
                    .to_vec(),
                ))
            })
            .clone())
        .size(px($size))
        .flex_none()
    }};
}
pub(super) use asset;
pub(super) fn engine(id: usize) -> Img {
    match id {
        1 => asset!("OpenSearch", 17.),
        2 => asset!("Solr", 17.),
        _ => asset!("Elasticsearch", 17.),
    }
}

fn caption(text: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .text_size(px(12.))
        .text_color(p.muted)
        .line_height(px(18.))
        .child(text.into())
}

// Only use the validated endpoint of the live session. Avoid displaying a
// proxy path, account, query or fragment alongside the connection alias.
fn toolbar_host(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return String::new();
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty() || host.contains('@') {
        return String::new();
    }
    let default = if scheme.eq_ignore_ascii_case("https") {
        443
    } else if scheme.eq_ignore_ascii_case("http") {
        80
    } else {
        return String::new();
    };
    if host.contains(':') && !host.ends_with(']') {
        host.to_owned()
    } else {
        format!("{host}:{default}")
    }
}
impl Workbench {
    pub(crate) fn go_home(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.confirm.is_some() || self.active().handshake.is_some() {
            return;
        }
        if self.active().form && !self.home {
            self.shelf.reconnect = None;
            if self.active().endpoint_at_connect.is_some() {
                self.discard_form(w, cx);
            } else {
                self.leave_offline_form(w, cx);
            }
            if !self.home {
                self.restore_focus(w, cx);
                cx.notify();
                return;
            }
        }
        self.home = true;
        self.home_open = true;
        if self.active().hide_left {
            self.sidebar_focus.focus(w, cx);
        } else {
            self.active().search.update(cx, |s, cx| s.focus(w, cx));
        }
        cx.notify()
    }
    pub(crate) fn close_home(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        self.home_open = false;
        self.home = false;
        self.restore_focus(w, cx);
        cx.notify()
    }
    pub(super) fn home_tab(&self, p: Palette, cx: &Context<Self>) -> Div {
        row()
            .rounded(px(7.))
            .when(self.home, |b| b.bg(p.raised).shadow_sm())
            .child(
                p.button("home")
                    .child(asset!("Home", 15.))
                    .child("首页")
                    .on_click(cx.listener(|s, _, w, cx| s.go_home(w, cx))),
            )
            .child(
                p.button("close-home")
                    .px(px(5.))
                    .child(I::Close)
                    .on_click(cx.listener(|s, _, w, cx| s.close_home(w, cx))),
            )
    }
    pub(crate) fn new_form(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.confirm.is_some() || self.protect_import(cx) {
            return;
        }
        let origin = self.form_origin();
        if self.spaces.len() == 1
            && self.active().unused_form(cx)
            && self.active().profile.is_none()
            && self.active().connection.is_null()
            && self.active().endpoint_at_connect.is_none()
            && self.active().authority.is_none()
            && self.active().user.read(cx).value().is_empty()
            && self.active().password.read(cx).value().is_empty()
            && self.active().alias.read(cx).value().is_empty()
            && self.active().url.read(cx).value().is_empty()
            && self.active().port.read(cx).value().is_empty()
            && self.active().path.read(cx).value().is_empty()
            && !self.active().basic
            && self.active().handshake.is_none()
        {
            self.home = false;
            self.active().url.update(cx, |s, cx| s.focus(w, cx));
            cx.notify()
        } else {
            self.add_connection(w, cx)
        }
        self.track_form(origin, true);
    }

    pub(super) fn connection_fields(&self, p: Palette, cx: &Context<Self>) -> Div {
        let ws = self.active();
        let bound = ws.engine_bound();
        let db = self.shelf.store.read();
        let folder = ws.form_folder.as_deref();
        let picker = Trigger::default();
        let label = folder
            .and_then(|id| db.folder(id).ok())
            .map_or("未分组", |f| f.name.as_str());
        column()
            .gap(px(9.))
            .flex_none()
            .child(bold("搜索引擎"))
            .child(
                row()
                    .gap(px(10.))
                    .children(TITLES.iter().enumerate().map(|(index, title)| {
                        let selected = index == ws.engine;
                        row()
                            .id(("engine", index))
                            .tab_index(0)
                            .focus_visible(move |b| b.bg(p.soft))
                            .flex_1()
                            .justify_center()
                            .h(px(58.))
                            .rounded(px(8.))
                            .gap(px(7.))
                            .border_1()
                            .border_color(if selected { p.accent } else { p.border })
                            .when(selected, |b| b.bg(p.soft))
                            .when(bound && !selected, |b| b.opacity(0.5))
                            .when(!bound, |b| b.cursor_pointer().hover(move |b| b.bg(p.soft)))
                            .child(engine(index))
                            .child(*title)
                            .on_click(cx.listener(move |s, _, w, cx| s.pick_engine(index, w, cx)))
                    })),
            )
            .child(
                row()
                    .gap(px(12.))
                    .child(
                        column().flex_1().gap(px(6.)).child(bold("连接名称")).child(
                            Input::new(&ws.alias)
                                .aria_label("连接名称")
                                .disabled(ws.handshake.is_some()),
                        ),
                    )
                    .child(
                        column()
                            .w(px(184.))
                            .gap(px(6.))
                            .child(bold("所属分组"))
                            .child(
                                p.button("form-group")
                                    .relative()
                                    .child(picker.track())
                                    .h(px(32.))
                                    .border_1()
                                    .border_color(p.border)
                                    .child(div().flex_1().truncate().child(label.to_owned()))
                                    .child(I::ChevronDown)
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if !s.can_connect(w, cx) {
                                            return;
                                        }
                                        let db = s.shelf.store.read();
                                        let mut choices = vec![
                                            Choice::new("未分组", |s, _, _| {
                                                s.active_mut().form_folder = None
                                            })
                                            .checked(s.active().form_folder.is_none()),
                                        ];
                                        for folder in &db.folders {
                                            let id = folder.id.clone();
                                            let checked =
                                                Some(&id) == s.active().form_folder.as_ref();
                                            choices.push(
                                                Choice::new(
                                                    db.breadcrumb(Some(&id)),
                                                    move |s, _, _| {
                                                        s.active_mut().form_folder = Some(id)
                                                    },
                                                )
                                                .checked(checked),
                                            );
                                        }
                                        choices.push(Choice::divider());
                                        choices.push(Choice::new("管理分组…", |s, w, cx| {
                                            s.open_panel(Page::Library, w, cx)
                                        }));
                                        s.choices(picker.bounds(), 186., choices, cx)
                                    })),
                            ),
                    ),
            )
    }
    pub(super) fn tree_head(&self, p: Palette, cx: &Context<Self>) -> Div {
        column()
            .flex_none()
            .px(px(8.))
            .pb(px(10.))
            .gap(px(4.))
            .child(
                row()
                    .h(px(42.))
                    .gap(px(6.))
                    .child(self.sidebar_toggle(p, cx))
                    .child(bold("连接"))
                    .child(spacer())
                    .child(
                        p.button("new-connection")
                            .h(px(26.))
                            .child(I::Plus)
                            .child("新建")
                            .on_click(cx.listener(|s, _, w, cx| s.new_form(w, cx))),
                    ),
            )
            .child(
                Input::new(&self.active().search)
                    .prefix(I::Search)
                    .cleanable(true)
                    .aria_label("搜索连接或资源"),
            )
    }
    pub(super) fn dashboard(&self, p: Palette, width: f32, cx: &Context<Self>) -> Div {
        let lib = self.shelf.store.read();
        let live = self.spaces.iter().filter(|s| s.live()).count();
        let metric = |name: &'static str, count: usize, color: u32, icon: Img, art: Img| {
            row()
                .flex_1()
                .min_w_0()
                .relative()
                .bg(p.raised)
                .border_1()
                .border_color(p.border)
                .rounded(px(16.))
                .shadow_md()
                .overflow_hidden()
                .h(px(96.))
                .gap(px(13.))
                .px(px(if width < 750. { 11. } else { 20. }))
                .child(
                    art.opacity(0.17)
                        .absolute()
                        .right_0()
                        .bottom_0()
                        .w(px(120.))
                        .h(px(85.)),
                )
                .child(
                    row()
                        .justify_center()
                        .rounded(px(13.))
                        .size(px(40.))
                        .bg(rgb(color))
                        .child(icon),
                )
                .child(
                    column().child(caption(name, p)).child(
                        bold(count.to_string())
                            .font_family(self.metric)
                            .text_size(px(28.))
                            .line_height(px(34.)),
                    ),
                )
        };
        let card = |name: &'static str, icon: Img| {
            column()
                .bg(p.raised)
                .border_1()
                .border_color(p.border)
                .rounded(px(16.))
                .shadow_md()
                .flex_1()
                .min_w_0()
                .h(px(284.))
                .child(
                    row()
                        .h(px(52.))
                        .gap(px(9.))
                        .px(px(20.))
                        .border_b_1()
                        .border_color(p.border)
                        .child(icon)
                        .child(bold(name).text_size(px(15.))),
                )
        };
        let item = |name: String, sub: String, label: &'static str, icon: Img| {
            row()
                .h(px(76.))
                .mx(px(10.))
                .px(px(10.))
                .gap(px(10.))
                .rounded(px(10.))
                .border_b_1()
                .border_color(p.border)
                .child(icon)
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap(px(5.))
                        .child(bold(name).truncate())
                        .child(caption(sub, p).truncate()),
                )
                .child(
                    div()
                        .rounded(px(15.))
                        .bg(p.surface)
                        .px(px(11.))
                        .py(px(5.))
                        .child(label),
                )
        };
        let empty = |label: &'static str| {
            column()
                .flex_1()
                .items_center()
                .justify_center()
                .child(caption(label, p))
        };
        let mut quick = card("快速开始", asset!("Bolt", 17.));
        if lib.profiles.is_empty() {
            quick = quick.child(empty("还没有保存的连接")).child(
                row().justify_center().pb(px(48.)).child(
                    p.primary_button("create-first")
                        .child("＋  新建连接")
                        .on_click(cx.listener(|s, _, w, cx| s.new_form(w, cx))),
                ),
            )
        }
        for (i, profile) in lib.profiles.iter().take(3).enumerate() {
            let a = &profile.address;
            let id = profile.id.clone();
            let folder = lib
                .folders
                .iter()
                .find(|f| Some(&f.id) == a.folder.as_ref())
                .map_or("未分组", |f| f.name.as_str());
            quick = quick.child(
                item(
                    a.name.clone(),
                    format!("{}   ·   {folder}", TITLES[a.engine]),
                    if self
                        .spaces
                        .iter()
                        .any(|ws| ws.profile.as_ref() == Some(&id) && ws.live())
                    {
                        "打开 →"
                    } else {
                        "连接 →"
                    },
                    engine(a.engine),
                )
                .id(("quick", i))
                .tab_index(0)
                .focus_visible(move |b| b.bg(p.soft).text_color(p.accent))
                .cursor_pointer()
                .hover(move |b| b.bg(p.soft))
                .on_click(cx.listener(move |s, _, w, cx| s.open_saved(&id, w, cx))),
            );
        }
        let mut saved = card("常用查询", asset!("Star", 17.));
        let mut count = 0;
        for f in lib
            .profiles
            .iter()
            .flat_map(|a| lib.favorites(&a.id).filter(|f| !f.owner.is_empty()))
            .chain(lib.favorites(""))
            .take(3)
        {
            let id = f.owner.clone();
            let t = &f.text;
            let favorite = f.id.clone();
            count += 1;
            let name = lib.profile(&id).map_or("共享", |p| p.address.name.as_str());
            saved = saved.child(
                item(
                    t.title.clone(),
                    format!("{name}   /   {}", t.target),
                    "打开 →",
                    asset!("Code", 17.),
                )
                .id(("quick-query", count as usize))
                .tab_index(0)
                .focus_visible(move |b| b.bg(p.soft).text_color(p.accent))
                .cursor_pointer()
                .hover(move |b| b.bg(p.soft))
                .on_click(cx.listener(move |s, _, w, cx| s.open_favorite(&id, &favorite, w, cx))),
            );
        }
        if count == 0 {
            saved = saved.child(empty("收藏的查询会显示在这里"))
        }
        let narrow = width < 720.;
        column()
            .flex_1()
            .min_w_0()
            .child(self.tab_bar(width, p, cx))
            .child(
                div()
                    .id("home-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(if narrow { 14. } else { 42. }))
                    .child(div().flex().gap(px(16.)).children([
                        metric(
                            "已保存连接",
                            lib.profiles.len(),
                            0xf5a221,
                            asset!("Db", 21.),
                            asset!("Artdb", 96.),
                        ),
                        metric(
                            "已连接",
                            live,
                            0x4184ee,
                            asset!("Plug", 21.),
                            asset!("Artplug", 96.),
                        ),
                        metric(
                            "引擎类型",
                            TITLES.len(),
                            0x905cea,
                            asset!("Stack", 21.),
                            asset!("Artstack", 96.),
                        ),
                    ]))
                    .child(
                        div()
                            .mt(px(24.))
                            .flex()
                            .gap(px(20.))
                            .when(narrow, |b| b.flex_col())
                            .child(quick.when(narrow, |b| b.flex_none()))
                            .child(saved.when(narrow, |b| b.flex_none())),
                    ),
            )
    }

    pub(super) fn favorite_count(&self, name: &str, cx: &App) -> usize {
        self.shelf
            .store
            .read()
            .favorites(self.owner(cx).unwrap_or(""))
            .filter(|f| f.text.target == name)
            .count()
    }
    pub(super) fn open_resource(
        &mut self,
        name: String,
        saved: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing(w, cx) || self.confirm.is_some() || !self.active().can_read_target(&name)
        {
            return;
        }
        if let Some(t) = self.active().tabs.iter().find(|t| {
            t.target == name
                && !t.failure.is_some_and(|f| f.code == "resource_not_found")
                && if saved {
                    t.favorites
                } else {
                    t.browse.is_some()
                }
        }) {
            self.activate(t.id, w, cx);
            return;
        }
        self.home = false;
        if !self.tab().target.is_empty()
            || !self.tab().title.is_empty()
            || self.tab().pending_condition(cx).is_some()
            || self.tab().content_changed(self.active().engine == 2, cx)
            || self.tab().alternate_changed(self.active().engine == 2, cx)
        {
            self.add_tab(w, cx)
        }
        self.select(name.clone(), w, cx);
        if self.tab().target != name {
            return;
        }
        if saved {
            let filter = input("", "搜索收藏名称或语句", w, cx);
            cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
            self.tab_mut().filter = filter;
            self.tab_mut().favorites = true;
            self.tab_mut().title = format!("收藏 · {name}");
        } else {
            self.tab_mut().browse = Some(Browse::new(
                self.display.page,
                self.active().engine == 2,
                self.display.browse_count(
                    self.active().engine == 2,
                    self.active().connection["version"].as_str().unwrap_or(""),
                ),
                w,
                cx,
            ));
            self.tab_mut().title = name;
            self.open_browse(w, cx)
        }
        self.active().search.update(cx, |s, cx| s.focus(w, cx));
        cx.notify()
    }
    pub(super) fn tools(&self, p: Palette, width: f32, cx: &Context<Self>) -> Div {
        let table = self.tab().browse.is_some();
        let ws = self.active();
        let compact = width < 640.;
        let busy = self.tab().pending.is_some();
        let small = width < 740. || self.display.icons;
        let cells = || {
            let toggle = |cell: bool| {
                let enabled = self.tab().grid.table_available()
                    && (!cell || self.tab().state == Status::Success);
                let active = if cell {
                    self.tab().cells.open
                } else {
                    self.tab().cells.details
                };
                let label = if cell {
                    "单元格编辑器"
                } else {
                    "记录详情"
                };
                p.button(if cell {
                    "cell-toggle"
                } else {
                    "details-toggle"
                })
                .aria_label(label)
                .tooltip(full_name(label.into()))
                .when(active && enabled, |b| {
                    b.bg(p.soft)
                        .text_color(p.accent)
                        .border_1()
                        .border_color(p.accent)
                })
                .when(!enabled, |b| b.opacity(0.46))
                .child(if cell { I::PanelBottom } else { I::FileText })
                .when(!small, |b| b.child(label))
                .on_click(cx.listener(move |s, _, w, cx| {
                    if cell {
                        s.show_cell(!active, w, cx)
                    } else {
                        s.show_details(!active, w, cx)
                    }
                }))
            };
            row().gap(px(3.)).child(toggle(true)).child(toggle(false))
        };
        let bar = row()
            .h(px(42.))
            .px(px(8.))
            .border_b_1()
            .border_color(p.border)
            .bg(p.raised);
        let bar = if table {
            bar.child(
                p.button("refresh")
                    .when(!self.can_run() && (!busy || self.tab().stopping()), |b| {
                        b.opacity(0.45).cursor_default()
                    })
                    .child(if busy { I::Square } else { I::RefreshCw })
                    .child(self.query_action(width, cx))
                    .on_click(cx.listener(|s, _, w, cx| {
                        if s.tab().pending.is_some() {
                            s.stop(w, cx)
                        } else {
                            s.run(w, cx)
                        }
                    })),
            )
            .child(cells())
            .child(
                p.button("filter")
                    .when(self.tab().blocked(), |b| b.opacity(0.45))
                    .when(self.tab().browse.as_ref().unwrap().visible, |b| {
                        b.bg(p.soft).text_color(p.accent)
                    })
                    .child({
                        let count = self
                            .tab()
                            .browse
                            .as_ref()
                            .unwrap()
                            .applied
                            .count(ws.engine == 2);
                        if count == 0 {
                            "筛选".to_owned()
                        } else {
                            format!("筛选 {count}")
                        }
                    })
                    .child(I::ChevronDown)
                    .on_click(cx.listener(|s, _, w, cx| {
                        if !s.composing(w, cx) && s.confirm.is_none() && !s.tab().blocked() {
                            if let Some(b) = &mut s.tab_mut().browse {
                                b.visible = !b.visible;
                                if !b.visible {
                                    s.tab().grid_focus.focus(w, cx);
                                }
                            }
                            cx.notify()
                        }
                    })),
            )
        } else {
            bar.child(self.run_button(p, cx))
                .child(
                    p.button("format")
                        .child("格式化")
                        .on_click(cx.listener(|s, _, w, cx| s.edit_json(None, w, cx))),
                )
                .when(width > 600., |b| {
                    b.child(
                        p.button("builder").child("条件查询").on_click(
                            cx.listener(|s, _, w, cx| s.open_panel(Page::Builder, w, cx)),
                        ),
                    )
                })
                .child(
                    p.button("records")
                        .aria_label("收藏与历史")
                        .tooltip(full_name("收藏与历史".into()))
                        .child(I::Star)
                        .when(!small, |b| b.child("收藏与历史"))
                        .on_click(cx.listener(|s, _, w, cx| s.open_panel(Page::Records, w, cx))),
                )
        };
        if ws.read_revoked {
            // Even a new, untargeted tab must offer recovery after the last
            // denied tab is closed. The old endpoint is not a live session.
            return bar
                .gap(px(6.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_right()
                        .text_color(p.muted)
                        .when_some(ws.endpoint_at_connect.as_ref(), |d, address| {
                            d.child(address.name.clone())
                        }),
                )
                .child(div().flex_none().text_color(p.danger).child("连接已失效"))
                .when(!self.tab().blocked(), |b| {
                    b.child(
                        p.primary_button("reconnect-session")
                            .flex_none()
                            .child("重新连接")
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.connection_dialog(FormMode::Retry, w, cx);
                            })),
                    )
                });
        }
        bar.when(
            !table && matches!(self.tab().state, Status::Success | Status::Partial),
            |b| b.child(cells()),
        )
        .child(
            p.button("choose-columns")
                .child("▥  列")
                .on_click(cx.listener(|s, _, w, cx| s.open_panel(Page::Columns, w, cx))),
        )
        .when(table, |b| {
            b.child(
                p.button("dsl")
                    .when(
                        self.tab()
                            .browse
                            .as_ref()
                            .is_none_or(|b| b.submitted.is_none()),
                        |d| d.opacity(0.45),
                    )
                    .child(if compact && ws.engine == 2 {
                        "Solr ↗"
                    } else if compact {
                        "DSL ↗"
                    } else if self.active().engine == 2 {
                        "Solr 参数 ↗"
                    } else {
                        "{}  DSL 查询 ↗"
                    })
                    .on_click(cx.listener(|s, _, w, cx| {
                        if s.composing(w, cx) || s.confirm.is_some() {
                            return;
                        }
                        let Some(b) = &s.tab().browse else { return };
                        let Some(body) = &b.submitted else { return };
                        let count = b.min_exact_count;
                        let mut t = s.tab().text(cx, false);
                        t.body = body.to_string();
                        t.title = format!(
                            "{} · {}",
                            if s.active().engine == 2 {
                                "Solr"
                            } else {
                                "DSL"
                            },
                            t.target
                        );
                        s.apply_text(t, w, cx);
                        s.tab_mut().preview_count = count;
                        s.tab_mut().copied_request = true;
                        s.shelf.note.clear();
                        cx.notify();
                    })),
            )
        })
        .when(width > if table { 852. } else { 928. }, |b| b.gap(px(6.)))
        .child(if let Some(endpoint) = &ws.endpoint_at_connect {
            let host = toolbar_host(&endpoint.url);
            let label = format!("{}    {host}", endpoint.name);
            div()
                .id("connected-server")
                .flex_1()
                .min_w_0()
                .flex()
                .justify_end()
                .items_center()
                .gap(px(6.))
                .px(px(4.))
                .tab_index(0)
                .aria_label(label.clone())
                .tooltip(full_name(label.clone()))
                .focus_visible(move |b| b.bg(p.soft).text_color(p.accent))
                .on_key_down(cx.listener(move |s, ev: &KeyDownEvent, w, cx| {
                    if ev.keystroke.key == "enter" && !s.composing(w, cx) {
                        s.shelf.note = label.clone();
                        cx.stop_propagation();
                        w.prevent_default();
                        cx.notify();
                    }
                }))
                .when(!compact, |b| b.child(engine(ws.engine)))
                .child(
                    column()
                        .max_w(px(196.))
                        .min_w_0()
                        .line_height(px(16.))
                        .child(div().truncate().child(endpoint.name.clone()))
                        .child(caption(host, p).truncate().text_ellipsis_middle()),
                )
                .into_any_element()
        } else {
            spacer().into_any_element()
        })
        .when(self.active().writes_enabled(), |b| {
            b.child(
                p.button("access")
                    .bg(p.soft)
                    .text_color(p.danger)
                    .child("恢复只读")
                    .on_click(cx.listener(|s, _, w, cx| s.access(w, cx))),
            )
        })
        .when(!self.active().writes_enabled(), |b| {
            b.child(
                div()
                    .id("readonly")
                    .flex_none()
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .bg(p.soft)
                    .text_color(p.accent)
                    .child("只读")
                    .when_some(ws.endpoint_at_connect.as_ref(), |d, address| {
                        d.tooltip(full_name(format!(
                            "{}    {}  ·  只读浏览",
                            address.name,
                            toolbar_host(&address.url)
                        )))
                    }),
            )
        })
        .child(
            p.button("management")
                .child("···")
                .tooltip(full_name("管理".into()))
                .on_click(cx.listener(|s, _, w, cx| s.open_panel(Page::Resources, w, cx))),
        )
        .child(
            p.button("right")
                .child(I::PanelRight)
                .tooltip(full_name("资源信息  Alt+F".into()))
                .on_click(cx.listener(|s, _, w, cx| s.fields_panel(false, w, cx))),
        )
    }
    pub(super) fn saved(&self, p: Palette, width: f32, cx: &Context<Self>) -> Div {
        let name = &self.tab().target;
        let mut list = div()
            .id("saved-items")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let search = self.tab().filter.read(cx).value().to_lowercase();
        let mut count = 0usize;
        for f in self
            .shelf
            .store
            .read()
            .favorites(self.owner(cx).unwrap_or(""))
            .filter(|f| {
                f.text.target == *name
                    && (f.text.title.to_lowercase().contains(&search)
                        || f.text.body.to_lowercase().contains(&search))
            })
        {
            let t = f.text.clone();
            count += 1;
            list = list.child(
                row()
                    .id(("favorite", count))
                    .tab_index(0)
                    .focus_visible(move |b| b.bg(p.soft).text_color(p.accent))
                    .h(px(64.))
                    .gap(px(12.))
                    .px(px(20.))
                    .border_b_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(move |b| b.bg(p.soft))
                    .child(asset!("Star", 16.))
                    .child(bold(t.title.clone()).w(px(180.)).truncate())
                    .child(
                        div()
                            .flex_1()
                            .font_family(self.mono)
                            .truncate()
                            .text_color(p.muted)
                            .child(t.body.split_whitespace().collect::<Vec<_>>().join(" ")),
                    )
                    .child(div().text_color(p.accent).child("打开 →"))
                    .on_click(cx.listener(move |s, _, w, cx| s.apply_text(t.clone(), w, cx))),
            );
        }
        column()
            .flex_1()
            .min_w_0()
            .bg(p.raised)
            .child(self.tab_bar(width, p, cx))
            .child(
                row()
                    .h(px(42.))
                    .px(px(20.))
                    .child(format!("{}  /  {name}", self.active().endpoint(cx).name)),
            )
            .child(
                row()
                    .h(px(58.))
                    .px(px(20.))
                    .child(bold(format!("收藏查询   {count}")))
                    .child(spacer())
                    .child(
                        div().w(px(220.)).child(
                            Input::new(&self.tab().filter)
                                .prefix(I::Search)
                                .aria_label("搜索收藏名称或语句"),
                        ),
                    ),
            )
            .child(
                row()
                    .h(px(32.))
                    .px(px(48.))
                    .bg(p.surface)
                    .child(caption("收藏名称", p).w(px(195.)))
                    .child(caption("查询预览", p)),
            )
            .when(count == 0, |b| {
                b.child(
                    caption(
                        if search.is_empty() {
                            "此资源还没有收藏"
                        } else {
                            "没有匹配的收藏"
                        },
                        p,
                    )
                    .p(px(24.)),
                )
            })
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::toolbar_host;

    #[test]
    fn toolbar_uses_real_ports_for_equal_aliases_and_omits_private_url_parts() {
        assert_eq!(toolbar_host("http://localhost:9200"), "localhost:9200");
        assert_eq!(toolbar_host("http://localhost:9300"), "localhost:9300");
        assert_eq!(toolbar_host("http://localhost"), "localhost:80");
        assert_eq!(toolbar_host("https://[::1]/solr"), "[::1]:443");
        assert_eq!(toolbar_host("https://[::1]:8443/solr"), "[::1]:8443");
        assert_eq!(
            toolbar_host("https://es.test/private?item=1#frag"),
            "es.test:443"
        );
        assert_eq!(toolbar_host("https://user:pass@es.test"), "");
    }
}
