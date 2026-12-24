use super::*;
use searchdbpad_desktop::{Result, query};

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

pub(crate) struct Browse {
    visible: bool,
    page: u64,
    more: Vec<(Entity<InputState>, Entity<InputState>)>,
    field: Entity<InputState>,
    value: Entity<InputState>,
    sort: Entity<InputState>,
    op: usize,
    desc: bool,
}
impl Browse {
    fn new(page: u64, w: &mut Window, cx: &mut App) -> Self {
        Self {
            page,
            visible: false,
            more: Vec::new(),
            field: input("", "字段", w, cx),
            value: input("", "值", w, cx),
            sort: input("", "排序字段", w, cx),
            op: 0,
            desc: true,
        }
    }
    pub(super) fn composing(&self, cx: &App) -> bool {
        self.more
            .iter()
            .any(|(f, v)| f.read(cx).is_composing() || v.read(cx).is_composing())
            || [&self.field, &self.value, &self.sort]
                .iter()
                .any(|x| x.read(cx).is_composing())
    }
}

fn combine(body: String, extra: Vec<(String, String)>) -> Result<String> {
    if extra.is_empty() {
        return Ok(body);
    }
    let mut doc = query::body(&body)?;
    let mut clauses = vec![doc["query"].take()];
    for (field, value) in extra {
        let term = query::simple(&field, "term", &value)?;
        clauses.push(query::body(&term)?["query"].take());
    }
    doc["query"] = json!({"bool":{"must":clauses}});
    Ok(serde_json::to_string_pretty(&doc).expect("JSON value"))
}
fn build(
    solr: bool,
    field: &str,
    op: usize,
    value: &str,
    sort: &str,
    desc: bool,
) -> Result<String> {
    let body = if solr {
        query::solr(
            if field.is_empty() { "*:*" } else { field },
            value,
            "",
            "0",
            "50",
        )?
    } else if field.is_empty() && value.is_empty() {
        query::page(DSL, false, 0, Some(50))?
    } else {
        query::page(
            &query::simple(field, query::OPERATORS[op], value)?,
            false,
            0,
            Some(50),
        )?
    };
    if sort.is_empty() {
        Ok(body)
    } else {
        query::sort_by(&body, solr, sort, desc)
    }
}
fn caption(text: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .text_size(px(12.))
        .text_color(p.muted)
        .line_height(px(18.))
        .child(text.into())
}
impl Workbench {
    pub(crate) fn go_home(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.confirm.is_some() || self.active().handshake.is_some() {
            return;
        }
        if self.active().form && !self.home {
            if self.active().endpoint_at_connect.is_some() {
                self.discard_form(w, cx);
                self.restore_focus(w, cx);
                cx.notify();
                return;
            }
            self.active_mut().clear_password(w, cx);
        }
        self.home = true;
        self.home_open = true;
        self.active().search.update(cx, |s, cx| s.focus(w, cx));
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
        if self.composing(w, cx) || self.confirm.is_some() {
            return;
        }
        if self.active().unused_form(cx)
            && self.active().profile.is_none()
            && self.active().connection.is_null()
            && self.active().authority.is_none()
            && self.active().user.read(cx).value().is_empty()
            && self.active().password.read(cx).value().is_empty()
            && self.active().alias.read(cx).value().is_empty()
            && self.active().url.read(cx).value() == ENDPOINT
            && !self.active().basic
            && self.active().handshake.is_none()
        {
            self.home = false;
            self.active().url.update(cx, |s, cx| s.focus(w, cx));
            cx.notify()
        } else {
            self.add_connection(w, cx)
        }
    }

    fn store_new(&mut self, connect: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect(w, cx) || self.active().engine_bound() {
            return;
        }
        let name = self.active().endpoint(cx).name;
        match self.save_profile(&name, self.active().form_folder.clone(), false, false, cx) {
            Ok(None) => {
                self.active_mut().error.clear();
                self.shelf.note = "已保存连接，密码未保存".into();
                if connect {
                    self.connect(w, cx)
                } else {
                    self.go_home(w, cx)
                }
            }
            Ok(Some(_)) => self.shelf.note = "已另存，请从连接库打开".into(),
            Err(err) => self.active_mut().error = err.message().to_owned(),
        }
        cx.notify()
    }
    pub(super) fn connection_fields(&self, p: Palette, cx: &Context<Self>) -> Div {
        let ws = self.active();
        let bound = ws.engine_bound();
        let db = self.shelf.store.read();
        let folder = ws
            .profile
            .as_ref()
            .and_then(|id| db.profile(id).ok())
            .and_then(|a| a.address.folder.as_deref())
            .or(ws.form_folder.as_deref());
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
                                    .h(px(32.))
                                    .border_1()
                                    .border_color(p.border)
                                    .child(div().flex_1().truncate().child(label.to_owned()))
                                    .child(I::ChevronDown)
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if !s.can_connect(w, cx) {
                                            return;
                                        }
                                        if bound || s.shelf.store.read().folders.is_empty() {
                                            s.open_panel(Page::Library, w, cx);
                                            return;
                                        }
                                        let folders = &s.shelf.store.read().folders;
                                        let i = folders
                                            .iter()
                                            .position(|f| {
                                                Some(&f.id) == s.active().form_folder.as_ref()
                                            })
                                            .map_or(0, |i| i + 1);
                                        s.active_mut().form_folder =
                                            folders.get(i).map(|f| f.id.clone());
                                        cx.notify()
                                    })),
                            ),
                    ),
            )
    }
    pub(super) fn connection_actions(&self, p: Palette, cx: &Context<Self>) -> Div {
        let new = !self.active().engine_bound();
        let busy = self.active().handshake.is_some();
        row()
            .gap(px(8.))
            .pt(px(15.))
            .border_t_1()
            .border_color(p.border)
            .child(
                p.button("test-connection")
                    .border_1()
                    .border_color(p.border)
                    .child("测试连接")
                    .on_click(cx.listener(|s, _, w, cx| s.try_connection(w, cx))),
            )
            .child(
                p.button("save-open")
                    .child("连接库")
                    .on_click(cx.listener(|s, _, w, cx| s.open_panel(Page::Library, w, cx))),
            )
            .child(spacer())
            .when(!busy, |b| {
                b.child(
                    p.button("dismiss-form")
                        .child("取消")
                        .on_click(cx.listener(|s, _, w, cx| s.go_home(w, cx))),
                )
            })
            .when(new && !busy, |b| {
                b.child(
                    p.button("save-only")
                        .border_1()
                        .border_color(p.border)
                        .child("仅保存")
                        .on_click(cx.listener(|s, _, w, cx| s.store_new(false, w, cx))),
                )
                .child(
                    p.button("temporary")
                        .child("临时连接")
                        .on_click(cx.listener(|s, _, w, cx| s.connect(w, cx))),
                )
            })
            .child(
                p.button("connect")
                    .bg(rgb(0x285dda))
                    .text_color(rgb(0xffffff))
                    .child(if busy {
                        "停止"
                    } else if new {
                        "保存并连接"
                    } else {
                        "连接"
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if busy {
                            s.stop_handshake(cx)
                        } else if new {
                            s.store_new(true, w, cx)
                        } else {
                            s.connect(w, cx)
                        }
                    })),
            )
    }
    pub(super) fn tree_head(&self, p: Palette, cx: &Context<Self>) -> Div {
        column()
            .flex_none()
            .p(px(10.))
            .gap(px(10.))
            .child(
                row()
                    .child(bold("连接"))
                    .child(spacer())
                    .child(
                        p.button("new-connection")
                            .h(px(26.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.raised)
                            .shadow_sm()
                            .child(I::Plus)
                            .child("新建")
                            .on_click(cx.listener(|s, _, w, cx| s.new_form(w, cx))),
                    )
                    .child(
                        p.button("hide-tree")
                            .child(I::PanelLeft)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.active_mut().hide_left = true;
                                cx.notify()
                            })),
                    ),
            )
            .child(
                Input::new(&self.active().search)
                    .prefix(I::Search)
                    .cleanable(true)
                    .aria_label("搜索连接或资源"),
            )
    }
    fn open_saved(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.confirm.is_some() {
            return;
        }
        if let Err(err) = self.load_profile(id, w, cx) {
            self.shelf.note = err.message().into()
        } else {
            self.home = false;
        }
        cx.notify()
    }
    pub(super) fn library_tree(&self, p: Palette, cx: &Context<Self>) -> Div {
        let lib = self.shelf.store.read();
        let q = self.active().search.read(cx).value().trim().to_lowercase();
        let mut list = div()
            .id("profiles")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(8.));
        for folder in lib.folders.iter().map(Some).chain([None]) {
            let mut heading = false;
            for (i, profile) in lib.profiles.iter().enumerate() {
                let a = &profile.address;
                if a.folder.as_deref() != folder.map(|f| f.id.as_str())
                    || (!a.name.to_lowercase().contains(&q)
                        && !lib
                            .favorites(&profile.id)
                            .any(|f| f.text.title.to_lowercase().contains(&q)))
                {
                    continue;
                }
                if !heading {
                    list = list.child(
                        row()
                            .h(px(34.))
                            .gap(px(7.))
                            .mt(px(7.))
                            .text_color(p.muted)
                            .child(I::ChevronDown)
                            .child(asset!("Folder", 16.))
                            .child(folder.map_or("未分组", |f| &f.name).to_string()),
                    );
                    heading = true;
                }
                let current = self.owner(cx) == Some(profile.id.as_str())
                    && self.active().live()
                    && !self.active().form;
                let id = profile.id.clone();
                let live = self
                    .spaces
                    .iter()
                    .any(|s| s.profile.as_ref() == Some(&id) && s.live());
                list = list.child(
                    row()
                        .id(("profile", i))
                        .tab_index(0)
                        .focus_visible(move |b| b.bg(p.soft).text_color(p.accent))
                        .cursor_pointer()
                        .rounded(px(7.))
                        .h(px(32.))
                        .pl(px(16.))
                        .pr(px(8.))
                        .gap(px(7.))
                        .hover(move |s| s.bg(p.soft))
                        .child(if current && !self.active().collapsed {
                            I::ChevronDown
                        } else {
                            I::ChevronRight
                        })
                        .child(engine(a.engine))
                        .child(div().flex_1().truncate().child(a.name.clone()))
                        .child(
                            div()
                                .text_color(if live { p.accent } else { p.muted })
                                .child(if live { "●" } else { "○" }),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if current {
                                s.active_mut().collapsed = !s.active().collapsed;
                                cx.notify()
                            } else {
                                s.open_saved(&id, w, cx)
                            }
                        })),
                );
                if current && !self.active().collapsed {
                    let names = Matches::matching(&self.active().catalog, "", |_, _| true);
                    let height = ((names.len + usize::from(self.active().expanded_name.is_some()))
                        .max(1) as f32
                        * 33.)
                        .min(380.);
                    list = list.child(self.resource_list(names, p, cx).flex_none().h(px(height)));
                }
            }
        }
        column()
            .bg(p.sidebar)
            .h_full()
            .flex_none()
            .child(self.tree_head(p, cx))
            .child(list)
            .child(
                p.button("library")
                    .child(I::HardDrive)
                    .child("连接库")
                    .on_click(cx.listener(|s, _, w, cx| s.open_panel(Page::Library, w, cx))),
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
                    p.button("create-first")
                        .bg(rgb(0x285dda))
                        .text_color(rgb(0xffffff))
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
                    "连接 →",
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
            let t = f.text.clone();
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
                .on_click(cx.listener(move |s, _, w, cx| {
                    if !id.is_empty() {
                        s.open_saved(&id, w, cx);
                        if s.active().profile.as_ref() != Some(&id) {
                            return;
                        }
                    }
                    s.home = false;
                    if s.active().live() {
                        s.apply_text(t.clone(), w, cx)
                    } else {
                        s.add_tab(w, cx);
                        s.tab_mut().load_text(t.clone(), w, cx);
                        s.tab_mut().target = t.target.clone();
                        s.shelf.note = "连接后请核对目标并手动运行".into();
                        cx.notify()
                    }
                })),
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
            self.tab_mut().browse = Some(Browse::new(self.display.page, w, cx));
            self.tab_mut().title = name;
            self.apply_filters(w, cx)
        }
        self.active().search.update(cx, |s, cx| s.focus(w, cx));
        cx.notify()
    }
    pub(super) fn filter_field(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        let solr = self.active().engine == 2;
        if let Some(b) = self.tab_mut().browse.as_mut() {
            b.visible = true;
            b.field.update(cx, |f, cx| {
                f.set_value(
                    if solr {
                        format!("{name}:*")
                    } else {
                        name.to_owned()
                    },
                    w,
                    cx,
                )
            });
            b.value.update(cx, |v, cx| v.focus(w, cx))
        }
        self.tab_mut().drawer = false;
        cx.notify()
    }
    fn apply_filters(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.tab().pending.is_some() {
            return;
        }
        let Some(b) = &self.tab().browse else { return };
        match build(
            self.active().engine == 2,
            b.field.read(cx).value().trim(),
            b.op,
            &b.value.read(cx).value(),
            b.sort.read(cx).value().trim(),
            b.desc,
        )
        .and_then(|body| {
            combine(
                body,
                b.more
                    .iter()
                    .map(|(f, v)| {
                        (
                            f.read(cx).value().to_string(),
                            v.read(cx).value().to_string(),
                        )
                    })
                    .collect(),
            )
        })
        .and_then(|body| query::page(&body, self.active().engine == 2, 0, Some(b.page)))
        {
            Ok(body) => {
                self.tab()
                    .editor
                    .update(cx, |e, cx| e.set_value(body, w, cx));
                self.tab_mut().reset();
                if self.running().is_none() {
                    self.run(w, cx)
                } else {
                    cx.notify()
                }
            }
            Err(_) => {
                self.tab_mut().state = Status::Error("请检查字段、筛选值与排序字段".into());
                cx.notify()
            }
        }
    }
    pub(super) fn filters(&self, p: Palette, cx: &Context<Self>) -> Option<Div> {
        let b = self.tab().browse.as_ref().filter(|b| b.visible)?;
        let solr = self.active().engine == 2;
        let field = |v: &Entity<InputState>, label: &'static str| {
            div()
                .w(px(113.))
                .min_w_0()
                .child(Input::new(v).aria_label(label))
        };
        Some(
            column()
                .flex_none()
                .bg(p.surface)
                .p(px(7.))
                .gap(px(5.))
                .child(
                    row()
                        .gap(px(6.))
                        .child(caption(if solr { "查询" } else { "筛选" }, p))
                        .child(field(&b.field, "字段或 q"))
                        .child(
                            p.button("operator")
                                .bg(p.raised)
                                .child(if solr {
                                    "fq"
                                } else {
                                    ["等于", "匹配", ">", "≥", "<", "≤", "存在"][b.op]
                                })
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if !solr {
                                        if let Some(b) = &mut s.tab_mut().browse {
                                            b.op = (b.op + 1) % 7
                                        }
                                        cx.notify()
                                    }
                                })),
                        )
                        .child(field(&b.value, "筛选值或 fq"))
                        .when(!solr && b.more.len() < 3, |bar| {
                            bar.child(
                                p.button("more-filters")
                                    .text_color(p.accent)
                                    .child("＋ 添加条件")
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        if s.composing(w, cx) {
                                            return;
                                        }
                                        let field = input("", "字段", w, cx);
                                        let value = input("", "值", w, cx);
                                        if let Some(b) = s.tab_mut().browse.as_mut() {
                                            b.more.push((field.clone(), value));
                                            field.update(cx, |e, cx| e.focus(w, cx));
                                            cx.notify()
                                        }
                                    })),
                            )
                        }),
                )
                .children(b.more.iter().enumerate().map(|(index, (key, value))| {
                    row()
                        .gap(px(6.))
                        .child(caption("并且", p))
                        .child(field(key, "附加字段"))
                        .child(caption("等于", p).w(px(43.)))
                        .child(field(value, "附加值"))
                        .child(
                            div()
                                .id(("remove-condition", index))
                                .cursor_pointer()
                                .tab_index(0)
                                .aria_label("移除条件")
                                .child(I::Close)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    if s.composing(w, cx) {
                                        return;
                                    }
                                    if let Some(b) = s.tab_mut().browse.as_mut() {
                                        if index < b.more.len() {
                                            b.more.remove(index);
                                            cx.notify()
                                        }
                                    }
                                })),
                        )
                }))
                .child(
                    row()
                        .gap(px(6.))
                        .child(caption("排序", p))
                        .child(field(&b.sort, "排序字段"))
                        .child(
                            p.button("direction")
                                .bg(p.raised)
                                .child(if b.desc { "降序" } else { "升序" })
                                .on_click(cx.listener(|s, _, _, cx| {
                                    if let Some(b) = &mut s.tab_mut().browse {
                                        b.desc = !b.desc
                                    }
                                    cx.notify()
                                })),
                        )
                        .child(
                            p.button("apply")
                                .bg(rgb(0x285dda))
                                .text_color(rgb(0xffffff))
                                .child("✓ 应用")
                                .on_click(cx.listener(|s, _, w, cx| s.apply_filters(w, cx))),
                        )
                        .child(p.button("reset").child("重置").on_click(cx.listener(
                            |s, _, w, cx| {
                                if s.composing(w, cx) || s.tab().pending.is_some() {
                                    return;
                                }
                                let page = s.tab().browse.as_ref().unwrap().page;
                                s.tab_mut().browse = Some(Browse::new(page, w, cx));
                                s.apply_filters(w, cx)
                            },
                        ))),
                ),
        )
    }
    pub(super) fn tools(&self, p: Palette, width: f32, cx: &Context<Self>) -> Div {
        let table = self.tab().browse.is_some();
        let busy = self.tab().pending.is_some();
        let bar = row()
            .h(px(42.))
            .px(px(8.))
            .border_b_1()
            .border_color(p.border)
            .bg(p.raised);
        let bar =
            if table {
                bar.child(
                    p.button("refresh")
                        .child(if busy { "停止" } else { "↻  刷新" })
                        .on_click(cx.listener(|s, _, w, cx| {
                            if s.tab().pending.is_some() {
                                s.stop(w, cx)
                            } else {
                                s.run(w, cx)
                            }
                        })),
                )
                .child(
                    p.button("filter")
                        .when(self.tab().browse.as_ref().unwrap().visible, |b| {
                            b.bg(p.soft).text_color(p.accent)
                        })
                        .child("筛选 ⌄")
                        .on_click(cx.listener(|s, _, w, cx| {
                            if !s.composing(w, cx) {
                                if let Some(b) = &mut s.tab_mut().browse {
                                    b.visible = !b.visible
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
                        b.child(p.button("builder").child("条件查询").on_click(
                            cx.listener(|s, _, w, cx| s.open_panel(Page::Builder, w, cx)),
                        ))
                    })
                    .child(
                        p.button("records").child("☆ 收藏与历史").on_click(
                            cx.listener(|s, _, w, cx| s.open_panel(Page::Records, w, cx)),
                        ),
                    )
            };
        bar.child(
            p.button("choose-columns")
                .child("▥  列")
                .on_click(cx.listener(|s, _, w, cx| s.open_panel(Page::Columns, w, cx))),
        )
        .when(table, |b| {
            b.child(
                p.button("dsl")
                    .child(if self.active().engine == 2 {
                        "Solr 参数 ↗"
                    } else {
                        "{}  DSL 查询 ↗"
                    })
                    .on_click(cx.listener(|s, _, w, cx| {
                        if s.composing(w, cx) {
                            return;
                        }
                        let mut t = s.tab().text(cx, false);
                        t.title = format!(
                            "{} · {}",
                            if s.active().engine == 2 {
                                "Solr"
                            } else {
                                "DSL"
                            },
                            t.target
                        );
                        s.apply_text(t, w, cx)
                    })),
            )
        })
        .child(spacer())
        .when(width > 680., |b| {
            b.gap(px(6.)).child(engine(self.active().engine)).child(
                div()
                    .max_w(px(170.))
                    .truncate()
                    .child(self.active().alias.read(cx).value().to_string()),
            )
        })
        .child(
            p.button("access")
                .bg(p.soft)
                .text_color(if self.active().writes_enabled() {
                    p.danger
                } else {
                    p.accent
                })
                .child(if self.active().writes_enabled() {
                    "允许写入"
                } else {
                    "只读"
                })
                .on_click(cx.listener(|s, _, w, cx| s.access(w, cx))),
        )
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
            .child(row().h(px(42.)).px(px(20.)).child(format!(
                "{}  /  {name}",
                self.active().alias.read(cx).value().to_string()
            )))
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
    use super::{build, combine, query};
    #[test]
    fn browse_queries() {
        let multiple = combine(
            build(false, "status", 0, "failed", "amount", true).unwrap(),
            vec![("city".into(), "上海".into())],
        )
        .unwrap();
        assert_eq!(
            query::body(&multiple).unwrap()["query"]["bool"]["must"][1]["term"]["city"],
            "上海"
        );
        for solr in [false, true] {
            let raw = build(solr, "", 0, "", "", false).unwrap();
            let q = query::body(&raw).unwrap();
            assert_eq!(q[if solr { "rows" } else { "size" }], 50);
        }
        let q = query::body(&build(false, "status", 0, "failed", "amount", true).unwrap()).unwrap();
        assert_eq!(q["sort"][0]["amount"], "desc");
        assert_eq!(q["query"]["term"]["status"], "failed");
        assert!(build(false, "", 0, "x", "", false).is_err());
        let q =
            query::body(&build(true, "*:*", 0, "status:failed", "amount", false).unwrap()).unwrap();
        assert_eq!(q["sort"], "amount asc");
        assert_eq!(q["fq"][0], "status:failed");
    }
}
