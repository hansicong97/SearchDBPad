use super::*;
use gpui_component::{
    IconName as I,
    input::{Editor, Enter, Input},
};

#[derive(Clone, Copy)]
pub struct Palette {
    pub ink: Rgba,
    pub muted: Rgba,
    pub border: Rgba,
    pub accent: Rgba,
    pub soft: Rgba,
    pub surface: Rgba,
    pub raised: Rgba,
    pub sidebar: Rgba,
    pub danger: Rgba,
}
impl Palette {
    fn new(dark: bool) -> Self {
        let color = |a, b| rgb(if dark { b } else { a });
        Self {
            ink: color(0x17262e, 0xe8f0f2),
            muted: color(0x556973, 0x9babb1),
            border: color(0xd6e1e4, 0x2b3a41),
            accent: color(0x0b7c78, 0x5cc7bb),
            soft: color(0xd8efec, 0x173d3e),
            surface: color(0xfbfcfc, 0x151f25),
            raised: color(0xffffff, 0x1b282f),
            sidebar: color(0xe9f0f1, 0x131e24),
            danger: color(0xb84d54, 0xf08c93),
        }
    }
    fn button(self, id: &'static str) -> Stateful<Div> {
        row()
            .id(id)
            .h(px(30.))
            .gap(px(7.))
            .px(px(9.))
            .rounded(px(5.))
            .cursor_pointer()
            .hover(move |s| s.bg(self.soft).text_color(self.accent))
    }
}
#[derive(Copy, Clone)]
enum Pane {
    Left,
    Right,
    Middle,
}
pub struct Layout {
    pub left: f32,
    pub right: f32,
    pub split: f32,
    pub drawer: bool,
    pub theme: usize,
    collapsed: bool,
    hide_left: bool,
    hide_right: bool,
    drag: Option<Pane>,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            left: 232.,
            right: 280.,
            split: 0.49,
            drawer: false,
            theme: 0,
            collapsed: false,
            hide_left: false,
            hide_right: false,
            drag: None,
        }
    }
}
const THEMES: [&str; 3] = ["跟随系统", "浅色", "深色"];
fn row() -> Div {
    div().flex().flex_none().items_center().whitespace_nowrap()
}
fn column() -> Div {
    div().flex().flex_col().min_h_0().overflow_hidden()
}
fn spacer() -> Div {
    div().flex_1()
}
fn bold(label: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(label.into())
}
fn hint(text: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .p(px(14.))
        .text_color(p.muted)
        .line_height(px(21.))
        .child(text.into())
}
fn narrow(w: &Window) -> bool {
    w.viewport_size().width < px(1040.)
}

impl Workbench {
    pub(super) fn fields_panel(&mut self, show: bool, w: &mut Window, cx: &mut Context<Self>) {
        if narrow(w) {
            self.layout.drawer = show || !self.layout.drawer;
        } else {
            self.layout.hide_right = !show && !self.layout.hide_right;
        }
        if show {
            self.filter.update(cx, |e, cx| e.focus(w, cx));
        }
        cx.notify();
    }
    fn header(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let small = w.viewport_size().width < px(840.);
        let busy = self.pending.is_some();
        let enabled = self.can_run() || busy;
        let engine = TITLES[self.engine];
        let version = self.connection["version"].as_str().unwrap_or_default();
        row()
            .h(px(54.))
            .px(px(14.))
            .gap(px(10.))
            .bg(p.raised)
            .border_b_1()
            .border_color(p.border)
            .child(
                p.button("settings")
                    .text_color(p.accent)
                    .child(I::HardDrive)
                    .when(!small, |b| {
                        b.child(div().max_w(px(210.)).truncate().child(if self.form {
                            "连接设置".into()
                        } else {
                            self.host.clone()
                        }))
                    })
                    .on_click(cx.listener(|s, _, _, cx| {
                        if s.pending.is_none() {
                            s.form = true;
                            s.layout.hide_left = false;
                            s.layout.drawer = false;
                            cx.notify()
                        }
                    })),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .child(format!("{engine} {version}")),
            )
            .child(div().text_color(p.muted).child("/"))
            .child(
                bold(if self.target.is_empty() {
                    "选择目标".into()
                } else {
                    self.target.clone()
                })
                .min_w_0()
                .truncate(),
            )
            .child(
                div()
                    .rounded(px(4.))
                    .px(px(7.))
                    .py(px(2.))
                    .text_size(px(12.))
                    .text_color(p.accent)
                    .bg(p.soft)
                    .child("只读"),
            )
            .child(spacer())
            .child(
                row()
                    .id("run")
                    .gap(px(7.))
                    .h(px(32.))
                    .rounded(px(6.))
                    .px(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .bg(if busy {
                        rgb(0xb84d54)
                    } else if enabled {
                        rgb(0x087973)
                    } else {
                        p.sidebar
                    })
                    .text_color(if enabled { rgb(0xffffff) } else { p.muted })
                    .when(enabled, |b| b.cursor_pointer().hover(|s| s.opacity(0.84)))
                    .child(if busy { I::Square } else { I::Play })
                    .child(if busy { "停止" } else { "运行" })
                    .when(!small, |b| {
                        b.child(div().text_size(px(11.)).opacity(0.85).child(if busy {
                            "Esc"
                        } else {
                            "Ctrl+Enter"
                        }))
                    })
                    .on_click(
                        cx.listener(
                            move |s, _, w, cx| if busy { s.stop(cx) } else { s.run(w, cx) },
                        ),
                    ),
            )
            .child(
                p.button("theme")
                    .child([I::Palette, I::Sun, I::Moon][self.layout.theme].clone())
                    .when(!small, |b| b.child(THEMES[self.layout.theme]))
                    .on_click(cx.listener(|s, _, w, cx| s.theme((s.layout.theme + 1) % 3, w, cx))),
            )
    }
    fn catalog(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let kind = match self.connection["resourceKind"].as_str() {
            Some("core") => "Core",
            Some("collection") => "Collection",
            _ => "索引",
        };
        let wrap = column().bg(p.sidebar).h_full().flex_none();
        if self.form {
            return wrap.child(
                div()
                    .id("connect-pane")
                    .size_full()
                    .overflow_y_scroll()
                    .child(
                        column()
                            .p(px(14.))
                            .gap(px(10.))
                            .child(row().child(bold("临时连接")).child(spacer()).when(
                                !self.connection.is_null(),
                                |b| {
                                    b.child(p.button("back").child("返回").on_click(cx.listener(
                                        |s, _, w, cx| {
                                            s.form = false;
                                            s.clear_password(w, cx);
                                            cx.notify()
                                        },
                                    )))
                                },
                            ))
                            .child(div().mt(px(6.)).text_color(p.muted).child("搜索引擎"))
                            .child(
                                p.button("engine")
                                    .bg(p.raised)
                                    .justify_between()
                                    .child(TITLES[self.engine])
                                    .child(I::ArrowRight)
                                    .on_click(cx.listener(|s, _, w, cx| s.switch_engine(w, cx))),
                            )
                            .child(div().text_color(p.muted).child("服务地址"))
                            .child(Input::new(&self.url).disabled(self.busy))
                            .child(
                                p.button("basic")
                                    .px_0()
                                    .child(if self.basic { I::Check } else { I::Square })
                                    .child("Basic 认证")
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        s.basic = !s.basic;
                                        s.clear_password(w, cx);
                                        cx.notify()
                                    })),
                            )
                            .when(self.basic, |b| {
                                b.child(Input::new(&self.user).disabled(self.busy))
                                    .child(Input::new(&self.password).disabled(self.busy))
                            })
                            .child(
                                row()
                                    .id("connect")
                                    .h(px(32.))
                                    .justify_center()
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(rgb(0x087973))
                                    .text_color(rgb(0xffffff))
                                    .hover(|s| s.opacity(0.88))
                                    .child(if self.busy { "连接中…" } else { "连接" })
                                    .on_click(cx.listener(|s, _, w, cx| s.connect(w, cx))),
                            )
                            .when(!self.error.is_empty(), |b| {
                                b.child(div().text_color(p.danger).child(self.error.clone()))
                            })
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.muted)
                                    .line_height(px(20.))
                                    .child(
                                        "HTTP 仅限本机。远程连接请使用 HTTPS。凭据仅用于本次会话。",
                                    ),
                            ),
                    ),
            );
        }
        let query = self.search.read(cx).value().trim().to_lowercase();
        let names = self
            .catalog
            .iter()
            .filter(|n| n.to_lowercase().contains(&query))
            .collect::<Vec<_>>();
        wrap.child(
            row()
                .px(px(14.))
                .h(px(41.))
                .gap(px(8.))
                .child(bold(kind))
                .child(div().text_color(p.muted).child(names.len().to_string()))
                .child(spacer())
                .child(p.button("change").child(I::Settings2).on_click(cx.listener(
                    |s, _, _, cx| {
                        if s.pending.is_none() {
                            s.form = true;
                            cx.notify()
                        }
                    },
                ))),
        )
        .child(
            div()
                .px(px(10.))
                .pb(px(10.))
                .child(Input::new(&self.search).prefix(I::Search).cleanable(true)),
        )
        .child(
            row()
                .h(px(32.))
                .gap(px(8.))
                .px(px(14.))
                .text_color(p.muted)
                .id("cluster")
                .cursor_pointer()
                .on_click(cx.listener(|s, _, _, cx| {
                    s.layout.collapsed = !s.layout.collapsed;
                    cx.notify()
                }))
                .child(if self.layout.collapsed {
                    I::ChevronRight
                } else {
                    I::ChevronDown
                })
                .child(I::Network)
                .child(div().truncate().child(self.host.clone())),
        )
        .child(
            div()
                .id("resource-tree")
                .when(self.layout.collapsed, |d| d.hidden())
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(8.))
                .when(names.is_empty(), |d| d.child(hint("没有匹配的资源", p)))
                .children(names.into_iter().enumerate().map(|(i, n)| {
                    let name = n.clone();
                    row()
                        .id(("name", i))
                        .h(px(33.))
                        .gap(px(8.))
                        .pl(px(30.))
                        .pr(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .when(self.target == *n, |b| {
                            b.bg(p.soft)
                                .text_color(p.accent)
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .hover(move |s| s.bg(p.soft))
                        .child(I::FileText)
                        .child(div().truncate().child(name.clone()))
                        .on_click(cx.listener(move |s, _, w, cx| s.select(name.clone(), w, cx)))
                })),
        )
    }
    fn mapping(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let fields = self.fields(cx);
        let message = if self.target.is_empty() {
            "选择目标后查看字段类型".to_string()
        } else if !self.schema_error.is_empty() {
            format!("{}。仍可手写查询。", self.schema_error)
        } else if self.schema.is_null() {
            "正在读取字段…".into()
        } else {
            "没有匹配字段".into()
        };
        column()
            .h_full()
            .bg(p.surface)
            .flex_none()
            .child(
                row()
                    .px(px(13.))
                    .gap(px(9.))
                    .h(px(41.))
                    .child(bold(if self.engine == 2 {
                        "Schema 字段"
                    } else {
                        "Mapping 字段"
                    }))
                    .child(div().text_color(p.muted).child(fields.len().to_string()))
                    .child(spacer())
                    .child(
                        p.button("fold")
                            .child(I::PanelRightClose)
                            .on_click(cx.listener(|s, _, w, cx| s.fields_panel(false, w, cx))),
                    ),
            )
            .child(
                div()
                    .px(px(12.))
                    .pb(px(10.))
                    .child(Input::new(&self.filter).prefix(I::Search).cleanable(true)),
            )
            .child(
                div()
                    .id("schema")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(6.))
                    .when(fields.is_empty(), |d| d.child(hint(message, p)))
                    .children(fields.into_iter().enumerate().map(|(i, f)| {
                        let name = f["name"].as_str().unwrap_or_default().to_owned();
                        let kind = f["type"].as_str().unwrap_or_default();
                        let key = if self.schema["uniqueKey"] == name {
                            "主键 · "
                        } else {
                            ""
                        };
                        row()
                            .id(("field", i))
                            .h(px(33.))
                            .gap(px(5.))
                            .px(px(8.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.soft).text_color(p.accent))
                            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(12.))
                                    .child(format!("{key}{kind}")),
                            )
                            .on_click(cx.listener(move |s, _, w, cx| s.insert(&name, w, cx)))
                    })),
            )
            .child(hint("点击字段插入光标处    Alt+F", p).text_size(px(12.)))
    }
    fn sash(&self, pane: Pane, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let horizontal = matches!(pane, Pane::Middle);
        div()
            .id(("split", pane as usize))
            .flex_none()
            .bg(p.border)
            .map(|b| {
                if horizontal {
                    b.w_full().h(px(4.)).cursor(CursorStyle::ResizeRow)
                } else {
                    b.h_full().w(px(4.)).cursor(CursorStyle::ResizeColumn)
                }
            })
            .hover(move |s| s.bg(p.accent))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if e.click_count == 2 {
                        match pane {
                            Pane::Left => s.layout.left = 232.,
                            Pane::Right => s.layout.right = 280.,
                            Pane::Middle => s.layout.split = 0.49,
                        }
                    } else {
                        s.layout.drag = Some(pane)
                    }
                    w.prevent_default();
                    cx.notify()
                }),
            )
    }
    // Kit 1.1 clears both edit stacks when a buffer becomes read-only. Only
    // take a display copy if a loading frame actually reaches the screen.
    fn prepare_loading_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.pending.as_mut() else {
            return;
        };
        if job.snapshot.is_some() || self.editor.read(cx).is_composing() {
            return;
        }
        let source = self.editor.read(cx);
        let text = source.value();
        let selection = source.selected_range();
        let scroll = source.scroll_offset();
        let focused = self.editor.focus_handle(cx).is_focused(w);
        let copy = cx.new(|cx| {
            EditorState::new(w, cx)
                .language("json")
                .line_number(true)
                .soft_wrap(false)
                .default_value(text)
        });
        copy.update(cx, |e, cx| {
            e.set_readonly(true, cx);
            e.set_selected_range(selection, cx);
            e.set_scroll_offset(scroll, cx);
            if focused {
                e.focus(w, cx)
            }
        });
        job.snapshot = Some(copy);
    }
    fn query(&self, p: Palette, height: f32, cx: &mut Context<Self>) -> Div {
        let snapshot = self.pending.as_ref().and_then(|job| job.snapshot.as_ref());
        let bar = row()
            .h(px(41.))
            .px(px(8.))
            .gap(px(12.))
            .border_b_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(
                p.button("left")
                    .child(I::PanelLeft)
                    .child("资源")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.layout.hide_left = !s.layout.hide_left;
                        cx.notify()
                    })),
            )
            .child(bold(if self.engine == 2 {
                "Solr 参数"
            } else {
                "查询 DSL"
            }))
            .child(spacer())
            .child(
                p.button("right")
                    .child("字段")
                    .child(I::PanelRight)
                    .on_click(cx.listener(|s, _, w, cx| s.fields_panel(false, w, cx))),
            );
        let mut result = div().flex_1().min_h_0().overflow_hidden().bg(p.raised);
        if self.state == Status::Success {
            result = result.child(self.grid.render(cx, p))
        } else {
            let msg = match &self.state {
                Status::Running => "正在查询…",
                Status::Error(v) => v,
                Status::Cancelled => "查询已停止，按 Ctrl+Enter 重新运行",
                _ if self.form => "连接搜索引擎后，在左侧选择查询目标",
                _ if self.target.is_empty() => "在左侧选择查询目标",
                _ => "按 Ctrl+Enter 运行查询",
            };
            result = result.child(
                column()
                    .size_full()
                    .justify_center()
                    .items_center()
                    .gap(px(6.))
                    .px(px(20.))
                    .text_color(if matches!(self.state, Status::Error(_)) {
                        p.danger
                    } else {
                        p.muted
                    })
                    .child(div().text_size(px(24.)).child(I::SquareTerminal))
                    .child(msg.to_owned()),
            );
        }
        column()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                column()
                    .h(px(height * self.layout.split))
                    .flex_none()
                    .bg(p.raised)
                    .child(bar)
                    .child(
                        div().flex_1().min_h_0().pt(px(6.)).child(
                            Editor::new(snapshot.unwrap_or(&self.editor))
                                .h(relative(1.))
                                .appearance(false)
                                .bordered(false)
                                .readonly(snapshot.is_some())
                                .aria_label("查询 JSON"),
                        ),
                    ),
            )
            .child(self.sash(Pane::Middle, p, cx))
            .child(result)
    }
    pub(super) fn composing(&self, w: &Window, cx: &App) -> bool {
        self.editor.read(cx).is_composing()
            || [
                &self.search,
                &self.filter,
                &self.url,
                &self.user,
                &self.password,
            ]
            .iter()
            .any(|field| field.read(cx).is_composing() && field.focus_handle(cx).is_focused(w))
    }

    fn shortcut(&mut self, ev: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &ev.keystroke;
        if self.composing(w, cx) {
            if key.key == "enter" {
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        match key.key.as_str() {
            "enter" if key.modifiers.control => {
                if !ev.is_held {
                    self.run(w, cx)
                }
            }
            "escape" | "." if key.key == "escape" || key.modifiers.control => {
                if self.pending.is_some() {
                    self.stop(cx)
                } else {
                    self.layout.drawer = false;
                    self.editor.update(cx, |e, cx| e.focus(w, cx));
                    cx.notify()
                }
            }
            "f" if key.modifiers.alt => self.fields_panel(true, w, cx),
            "end" | "home"
                if key.modifiers.control && key.modifiers.alt && self.state == Status::Success =>
            {
                let end = self.grid.payload()["hits"]
                    .as_array()
                    .map_or(0, |h| h.len().saturating_sub(1));
                self.grid.scroll_to(if key.key == "home" { 0 } else { end });
                cx.notify()
            }
            _ => return,
        }
        cx.stop_propagation();
        w.prevent_default();
    }
}
impl Render for Workbench {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare_loading_editor(w, cx);
        let p = Palette::new(Theme::global(cx).is_dark());
        let width = f32::from(w.viewport_size().width);
        let height = f32::from(w.viewport_size().height) - 84.;
        let cap = (width / 3.4).clamp(184., 380.);
        let drawer = narrow(w) && self.layout.drawer;
        let text = match self.state {
            Status::Idle => "就绪",
            Status::Running => "查询中",
            Status::Success => "已完成",
            Status::Cancelled => "已停止",
            Status::Error(_) => "查询失败",
        };
        let footer = row()
            .h(px(30.))
            .gap(px(18.))
            .px(px(15.))
            .border_t_1()
            .border_color(p.border)
            .bg(p.surface)
            .text_color(p.muted)
            .text_size(px(12.))
            .child(
                bold(text).text_color(if matches!(self.state, Status::Error(_)) {
                    p.danger
                } else {
                    p.accent
                }),
            )
            .when(self.state == Status::Success, |b| {
                b.child(format!(
                    "服务端 {} ms      客户端 {} ms",
                    self.grid.payload()["took"],
                    self.elapsed
                ))
            })
            .child(spacer())
            .child("仅本次会话")
            .child("GPUI 预览");
        #[cfg(feature = "probe")]
        self.observe_render(w, cx);
        column()
            .size_full()
            .font_family("Microsoft YaHei UI")
            .text_size(px(13.))
            .text_color(p.ink)
            .bg(p.surface)
            // GPUI dispatches bound actions before raw key events. An editor
            // Enter action could replace marked text with a newline before
            // the shortcut listener gets a chance to check the composition.
            .capture_action(cx.listener(|s, _: &Enter, w, cx| {
                if s.composing(w, cx) {
                    cx.stop_propagation();
                    w.prevent_default();
                }
            }))
            .capture_key_down(cx.listener(Self::shortcut))
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    s.layout.drag = None;
                    return;
                }
                match s.layout.drag {
                    Some(Pane::Left) => {
                        s.layout.left = (f32::from(e.position.x) - 2.).clamp(184., cap)
                    }
                    Some(Pane::Right) => {
                        s.layout.right = (width - f32::from(e.position.x) - 2.).clamp(184., cap)
                    }
                    Some(Pane::Middle) => {
                        s.layout.split =
                            ((f32::from(e.position.y) - 56.) / height).clamp(0.24, 0.76)
                    }
                    None => return,
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.layout.drag = None),
            )
            .child(self.header(p, w, cx))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .when(!self.layout.hide_left, |d| {
                        d.child(self.catalog(p, cx).w(px(self.layout.left.min(cap))))
                            .child(self.sash(Pane::Left, p, cx))
                    })
                    .child(self.query(p, height, cx))
                    .when(!narrow(w) && !self.layout.hide_right, |d| {
                        d.child(self.sash(Pane::Right, p, cx))
                            .child(self.mapping(p, cx).w(px(self.layout.right.min(cap))))
                    })
                    .when(drawer, |d| {
                        d.child(
                            self.mapping(p, cx)
                                .w(px(self.layout.right))
                                .absolute()
                                .top_0()
                                .right_0()
                                .shadow_lg()
                                .border_l_1()
                                .border_color(p.border)
                                .occlude(),
                        )
                    }),
            )
            .child(footer)
    }
}
