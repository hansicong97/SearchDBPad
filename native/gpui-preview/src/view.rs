mod appearance;
mod connection_form;
mod connection_tree;
mod profile_actions;
pub(crate) use searchdbpad_desktop::store::DisplaySettings;
mod desk;
mod feedback;
mod filter_bar;
pub(crate) use filter_bar::{Browse, Submission};
mod cell_dock;
mod dates;
pub(crate) use cell_dock::CellDock;
pub(crate) use dates::Dates;
use desk::*;
mod lists;
use super::*;
use gpui_component::{
    IconName as I,
    input::{Editor, Enter, Escape, Input, Replace, Search},
    tooltip::Tooltip,
};
pub(super) use lists::Matches;
use searchdbpad_desktop::store::Geometry;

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
            ink: color(0x222327, 0xf0f0f2),
            muted: color(0x62646e, 0xb2b3be),
            border: color(0xdddfe4, 0x414146),
            accent: color(0x2658c5, 0x93b6ff),
            soft: color(0xeaf0fd, 0x293551),
            surface: color(0xf7f7f8, 0x242427),
            raised: color(0xffffff, 0x1c1c1f),
            sidebar: color(0xf4f4f6, 0x202023),
            danger: color(0xb04336, 0xff9c90),
        }
    }
    fn primary_button(self, id: &'static str) -> Stateful<Div> {
        self.button(id)
            .bg(rgb(0x285dda))
            .text_color(rgb(0xffffff))
            .hover(|b| b.bg(rgb(0x1f4fc5)).text_color(rgb(0xffffff)))
            .focus_visible(|b| {
                b.bg(rgb(0x1f4fc5))
                    .text_color(rgb(0xffffff))
                    .border_color(rgb(0x94b7ff))
            })
    }
    pub(super) fn button(self, id: &'static str) -> Stateful<Div> {
        let node = row().id(id);
        #[cfg(feature = "probe")]
        let node = studio::driver::mark(node, &id.into());
        node.tab_index(0)
            .focus_visible(move |b| {
                b.bg(self.soft)
                    .text_color(self.accent)
                    .border_1()
                    .border_color(self.accent)
            })
            .h(px(30.))
            .gap(px(7.))
            .px(px(9.))
            .rounded(px(5.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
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
    pub theme: usize,
    drag: Option<Pane>,
}
impl Layout {
    pub(super) fn from_geometry(sizes: Geometry, theme: usize) -> Self {
        Self {
            left: sizes.left.into(),
            right: sizes.right.into(),
            split: f32::from(sizes.split) / 1000.,
            theme,
            drag: None,
        }
    }
}

pub(crate) fn full_name(name: String) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |w, cx| Tooltip::new(name.clone()).max_w(px(520.)).build(w, cx)
}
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
    fn save_split(&mut self, cx: &mut Context<Self>) {
        let prior = self.shelf.store.read().geometry;
        let next = Geometry {
            left: self.layout.left.round() as u16,
            right: self.layout.right.round() as u16,
            split: (self.layout.split * 1000.).round() as u16,
            ..prior
        }
        .normalized();
        self.persist_geometry(next, cx);
    }
    fn persist_geometry(&mut self, next: Geometry, cx: &mut Context<Self>) {
        if self.shelf.store.read().geometry != next {
            self.shelf.store.edit().geometry = next;
            self.schedule_save(cx);
        }
    }
    pub(super) fn reset_layout(&mut self, cx: &mut Context<Self>) {
        let sizes = Geometry::default();
        self.layout = Layout::from_geometry(sizes, self.layout.theme);
        for ws in &mut self.spaces {
            ws.hide_left = false;
            ws.hide_right = sizes.hide_right;
            for tab in &mut ws.tabs {
                tab.drawer = false;
            }
        }
        self.persist_geometry(sizes, cx);
        cx.notify();
    }
    pub(super) fn fields_panel(&mut self, show: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.tab().favorites || self.home {
            return;
        }
        if narrow(w) {
            self.tab_mut().drawer = show || !self.tab().drawer;
        } else {
            self.active_mut().hide_right = !show && !self.active().hide_right;
            self.persist_geometry(
                Geometry {
                    hide_right: self.active().hide_right,
                    ..self.shelf.store.read().geometry
                },
                cx,
            );
        }
        if show {
            self.tab().filter.update(cx, |e, cx| e.focus(w, cx));
        } else if self.tab().filter.focus_handle(cx).is_focused(w) {
            self.tab().displayed().update(cx, |e, cx| e.focus(w, cx));
        }
        cx.notify();
    }
    fn connection_bar(&self, width: f32, p: Palette, cx: &Context<Self>) -> Div {
        let count = (((width - 96.) / 205.).floor() as usize)
            .max(2)
            .min(self.spaces.len());
        let first = self
            .selected
            .saturating_sub(count / 2)
            .min(self.spaces.len() - count);
        let overflow = count < self.spaces.len();
        let item_width = ((width - if overflow { 96. } else { 20. }) / count as f32).min(275.);
        row()
            .h(px(38.))
            .px(px(10.))
            .bg(p.sidebar)
            .border_b_1()
            .border_color(p.border)
            .children(self.spaces[first..first + count].iter().map(|space| {
                let id = space.id;
                let key = space.profile.clone();
                let selected = id == self.active().id;
                let transfer = space.tray_label();
                let label = if space.read_revoked {
                    transfer.map_or_else(|| "已失效".to_owned(), |task| format!("已失效 · {task}"))
                } else if let Some(task) = transfer {
                    task
                } else if !space.error.is_empty() {
                    "连接失败".into()
                } else if space.handshake.is_some() {
                    "连接中…".into()
                } else if space.host.is_empty() {
                    "未连接".into()
                } else {
                    space.host.clone()
                };
                row()
                    .id(("connection", id))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, ev: &MouseDownEvent, w, cx| {
                            s.connection_menu(key.clone(), Some(id), ev.position, w, cx)
                        }),
                    )
                    .tooltip(full_name(format!("{}   {}", space.title(cx), label)))
                    .w(px(item_width))
                    .h(px(30.))
                    .px(px(10.))
                    .gap(px(8.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .bg(if selected { p.raised } else { p.sidebar })
                    .text_color(if selected { p.accent } else { p.muted })
                    .hover(move |b| b.bg(p.soft))
                    .child(bold(space.title(cx)).max_w(px(104.)).truncate())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .when(space.read_revoked || !space.error.is_empty(), |b| {
                                b.text_color(p.danger)
                            })
                            .child(label),
                    )
                    .when(space.running().is_some(), |b| {
                        b.child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.accent)
                                .child("运行中"),
                        )
                    })
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                    .on_click(cx.listener(move |s, _, w, cx| s.activate_connection(id, w, cx)))
            }))
            .child(spacer())
            .when(overflow, |b| {
                b.child(
                    p.button("prev-connection")
                        .child(I::ChevronLeft)
                        .on_click(cx.listener(|s, _, w, cx| s.cycle_connection(true, w, cx))),
                )
                .child(
                    p.button("next-connection")
                        .child(I::ChevronRight)
                        .on_click(cx.listener(|s, _, w, cx| s.cycle_connection(false, w, cx))),
                )
            })
    }
    fn header(&self, p: Palette, _w: &Window, cx: &mut Context<Self>) -> Div {
        if self.confirm == Some(Close::Connection) {
            let space = self.active();
            let copies = if space.tabs.iter().any(|t| t.cells.has_changes()) {
                "及单元格草稿"
            } else {
                ""
            };
            let message = format!(
                "关闭连接并丢弃 {} 个查询{copies}？  {}    {}",
                space.tabs.len(),
                space.title(cx),
                space.host
            );
            return row()
                .h(px(54.))
                .px(px(14.))
                .gap(px(10.))
                .bg(p.raised)
                .border_b_1()
                .border_color(p.border)
                .child(
                    div()
                        .text_color(p.danger)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(message),
                )
                .child(
                    p.button("keep-connection")
                        .track_focus(&self.keep_focus)
                        .child("保留  Esc")
                        .on_click(cx.listener(|s, _, w, cx| s.keep_open(w, cx))),
                )
                .child(
                    p.button("discard-connection")
                        .text_color(p.danger)
                        .child(if space.running().is_some() || space.handshake.is_some() {
                            "停止并关闭"
                        } else {
                            "确认关闭"
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.disconnect(w, cx))),
                );
        }
        row()
            .h(px(42.))
            .px(px(14.))
            .gap(px(9.))
            .bg(p.raised)
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .id("brand")
                    .cursor_pointer()
                    .child(asset!("K-token-small", 26.))
                    .tooltip(full_name("首页  Alt+Home".into()))
                    .on_click(cx.listener(|s, _, w, cx| s.go_home(w, cx))),
            )
            .child(self.menu_bar())
            .child(spacer())
            .child(
                row()
                    .id("ai-placeholder")
                    .gap(px(5.))
                    .child(
                        asset!("Sparkle", 16.).when(Theme::global(cx).is_dark(), |b| {
                            b.bg(rgb(0xe5e6ec)).rounded(px(4.))
                        }),
                    )
                    .child("AI")
                    .tooltip(full_name("AI 助手 · 暂未开放".into())),
            )
            .child(
                p.button("preferences")
                    .aria_label("设置")
                    .border_l_1()
                    .border_color(p.border)
                    .child(I::Settings2)
                    .tooltip(full_name("设置  Ctrl+,".into()))
                    .on_click(cx.listener(|s, _, w, cx| s.open_panel(Page::Preferences, w, cx))),
            )
    }
    fn run_button(&self, p: Palette, cx: &Context<Self>) -> Div {
        let small = true;
        let busy = self.tab().pending.is_some();
        let other = self.running().filter(|&id| id != self.tab().id);
        let stopping = self.tab().stopping();
        let enabled = self.can_run() || busy && !stopping || other.is_some();
        row().child(
            row()
                .id("run")
                .tab_index(0)
                .focus_visible(move |b| b.border_2().border_color(p.accent))
                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                .gap(px(7.))
                .h(px(32.))
                .rounded(px(6.))
                .px(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .bg(if other.is_some() {
                    p.soft
                } else if busy {
                    rgb(0xb84d54)
                } else if enabled {
                    rgb(0x285dda)
                } else {
                    p.sidebar
                })
                .text_color(if other.is_some() {
                    p.accent
                } else if enabled {
                    rgb(0xffffff)
                } else {
                    p.muted
                })
                .when(enabled, |b| b.cursor_pointer().hover(|s| s.opacity(0.84)))
                .when_some(other, |b, id| b.child(format!("查询 {id} 运行中 ↗")))
                .when(other.is_none(), |b| {
                    b.child(if busy { I::Square } else { I::Play })
                        .child(if busy {
                            if stopping {
                                "正在停止…"
                            } else {
                                "停止"
                            }
                        } else if self.tab().state == Status::Cancelled {
                            "重新查询"
                        } else if self.tab().state == Status::Partial {
                            "重试"
                        } else {
                            "运行"
                        })
                        .when(!small, |b| {
                            b.child(div().text_size(px(11.)).opacity(0.85).child(if busy {
                                "Esc"
                            } else {
                                "Ctrl+Enter"
                            }))
                        })
                })
                .on_click(cx.listener(move |s, _, w, cx| {
                    if let Some(id) = other {
                        s.activate(id, w, cx)
                    } else if busy {
                        s.stop(w, cx)
                    } else {
                        s.run(w, cx)
                    }
                })),
        )
    }
    fn connection_form(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let wrap = column().bg(p.sidebar).h_full().flex_none();
        wrap.child(
            div()
                .id(("connect-pane", self.active().id))
                .size_full()
                .overflow_y_scroll()
                .child(
                    column()
                        .p(px(22.))
                        .gap(px(12.))
                        .child(self.connection_fields(p, cx))
                        .child(self.address_fields(p, cx))
                        .when(
                            self.active()
                                .service_url(cx)
                                .map(|url| url.starts_with("https://"))
                                .unwrap_or(self.active().https),
                            |b| {
                                let selected = self.active().authority.is_some();
                                b.child(
                                    p.button("tls-authority")
                                        .text_color(if selected { p.danger } else { p.accent })
                                        .child(if selected {
                                            "移除临时证书"
                                        } else {
                                            "临时信任证书…"
                                        })
                                        .on_click(
                                            cx.listener(|s, _, w, cx| s.choose_authority(w, cx)),
                                        ),
                                )
                            },
                        )
                        .child(
                            p.button("basic")
                                .px_0()
                                .child(if self.active().basic {
                                    I::Check
                                } else {
                                    I::Square
                                })
                                .child("Basic 认证（账号和密码）")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    if !s.can_connect(w, cx) {
                                        return;
                                    }
                                    let space = s.active_mut();
                                    space.basic = !space.basic;
                                    space.error.clear();
                                    space.clear_password(w, cx);
                                    cx.notify()
                                })),
                        )
                        .when(self.active().basic, |b| b.child(self.basic_fields(p, cx)))
                        .when(!self.active().test_message.is_empty(), |b| {
                            b.child(
                                div()
                                    .text_color(p.accent)
                                    .line_height(px(20.))
                                    .child(self.active().test_message.clone()),
                            )
                        })
                        .when(!self.active().error.is_empty(), |b| {
                            b.child(
                                div()
                                    .text_color(p.danger)
                                    .child(self.active().error.clone()),
                            )
                        })
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .line_height(px(20.))
                                .child(if self.active().authority.is_some() {
                                    "临时证书仅用于下一次连接或测试，不使用已保存的密码。"
                                } else if self
                                    .owner(cx)
                                    .and_then(|id| self.shelf.store.read().profile(id).ok())
                                    .is_some_and(|p| p.remembered())
                                {
                                    "密码留空时使用已保护的凭据。修改地址或用户名后不会沿用。"
                                } else {
                                    "远程首选 HTTPS。远程 HTTP 仅限无认证，需逐次确认。"
                                }),
                        )
                        .child(self.connection_actions(p, cx)),
                ),
        )
    }
    fn mapping(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let fields = self.fields(cx);
        let message = if self.tab().target.is_empty() {
            "选择目标后查看字段类型".to_string()
        } else if !self.tab().schema_error.is_empty() {
            format!("{}。仍可手写查询。", self.tab().schema_error)
        } else if self.tab().schema.is_null() {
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
                    .child(bold(
                        if self.tab().browse.is_some() && self.active().engine != 2 {
                            "可筛选的字段"
                        } else if self.active().engine == 2 {
                            "Schema 字段"
                        } else {
                            "Mapping 字段"
                        },
                    ))
                    .child(div().text_color(p.muted).child(fields.len.to_string()))
                    .child(spacer())
                    .child(
                        p.button("fold")
                            .child(I::PanelRightClose)
                            .on_click(cx.listener(|s, _, w, cx| s.fields_panel(false, w, cx))),
                    ),
            )
            .child(
                row().justify_between().px(px(6.)).pb(px(6.)).children(
                    ["概览", "字段", "映射", "别名", "分片", "设置"]
                        .into_iter()
                        .enumerate()
                        .filter(|(i, _)| self.active().engine != 2 || *i < 2)
                        .map(|(i, name)| {
                            row()
                                .id(("resource-section", i))
                                .tab_index(0)
                                .cursor_pointer()
                                .px(px(4.))
                                .h(px(30.))
                                .when(i == 1, |b| {
                                    b.border_b_2().border_color(p.accent).text_color(p.accent)
                                })
                                .hover(move |b| b.bg(p.soft))
                                .child(name)
                                .on_click(
                                    cx.listener(move |s, _, w, cx| s.resource_section(i, w, cx)),
                                )
                        }),
                ),
            )
            .child(
                div().px(px(12.)).pb(px(10.)).child(
                    Input::new(&self.tab().filter)
                        .prefix(I::Search)
                        .cleanable(true),
                ),
            )
            .child(self.field_list(fields, message, p, cx))
            .child(
                hint(
                    if self.tab().browse.is_some() {
                        "点击字段填入筛选条件"
                    } else {
                        "点击字段插入光标处    Alt+F"
                    },
                    p,
                )
                .text_size(px(12.)),
            )
    }
    fn sash(&self, pane: Pane, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let horizontal = matches!(pane, Pane::Middle);
        let id = ElementId::from(("split", pane as usize));
        let sash = div().id(id.clone());
        #[cfg(feature = "probe")]
        let sash = studio::driver::mark(sash, &id);
        sash.flex_none()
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
                        s.save_split(cx);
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
        let tab = self.tab_mut();
        let Some(job) = tab.pending.as_mut() else {
            return;
        };
        if job.stopped || job.snapshot.is_some() || tab.editor.read(cx).is_composing() {
            return;
        }
        let source = tab.editor.read(cx);
        let text = source.value();
        let selection = source.selected_range();
        let scroll = source.scroll_offset();
        let focused = tab.editor.focus_handle(cx).is_focused(w);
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
    fn tab_bar(&self, width: f32, p: Palette, cx: &Context<Self>) -> Div {
        let bar = row()
            .h(px(42.))
            .px(px(8.))
            .when(self.active().hide_left, |d| {
                d.child(self.sidebar_toggle(p, cx))
            })
            .gap(px(4.))
            .bg(p.sidebar)
            .border_b_1()
            .border_color(p.border);
        if let Some(Close::Tab(id)) = self.confirm {
            let closing = self.active().tabs.iter().find(|t| t.id == id);
            let target = closing.map(|t| t.target.as_str()).unwrap_or_default();
            let copies = if closing.is_some_and(|t| t.cells.has_changes()) {
                "和单元格草稿"
            } else {
                ""
            };
            let busy = self.running() == Some(id);
            return bar
                .px(px(9.))
                .gap(px(5.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(p.danger)
                        .child(format!("关闭查询 {id} 并丢弃内容{copies}？  {target}")),
                )
                .child(
                    p.button("dismiss")
                        .track_focus(&self.keep_focus)
                        .child("保留  Esc")
                        .on_click(cx.listener(|s, _, w, cx| s.keep_open(w, cx))),
                )
                .child(
                    p.button("discard")
                        .text_color(p.danger)
                        .child(if busy {
                            "停止并关闭"
                        } else {
                            "确认关闭"
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.confirm_close(w, cx))),
                );
        }
        if let Some(Close::Reset(_)) = self.confirm {
            return bar
                .px(px(8.))
                .gap(px(6.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(p.danger)
                        .text_size(px(12.))
                        .child("清除全部条件和排序？未应用的修改将丢失。"),
                )
                .child(
                    p.button("keep-filter")
                        .track_focus(&self.keep_focus)
                        .child("保留修改")
                        .on_click(cx.listener(|s, _, w, cx| s.keep_open(w, cx))),
                )
                .child(
                    p.button("clear-filter")
                        .text_color(p.danger)
                        .child("清除并查询")
                        .on_click(cx.listener(|s, _, w, cx| s.clear_filters(true, w, cx))),
                );
        }
        let width = width - if self.active().hide_left { 36. } else { 0. };
        let bar = bar.when(self.home_open, |b| b.child(self.home_tab(p, cx)));
        let width = width - if self.home_open { 105. } else { 0. };
        if self.active().tabs.len() == 1
            && self.tab().target.is_empty()
            && !self.tab().content_changed(self.active().engine == 2, cx)
            && (self.home || self.active().form)
        {
            return bar;
        }
        let overflow = self.active().tabs.len() as f32 * 130. > width - 42.;
        let available = width - if overflow { 120. } else { 42. };
        let count = ((available / 126.).floor() as usize)
            .max(1)
            .min(self.active().tabs.len());
        let first = self
            .active()
            .current
            .saturating_sub(count / 2)
            .min(self.active().tabs.len() - count);
        let item_width = (available / count as f32 - 4.).clamp(75., 152.);
        bar.children(self.active().tabs[first..first + count].iter().map(|tab| {
            let id = tab.id;
            let selected = !self.home && id == self.tab().id;
            let tint = match tab.state {
                Status::Running => p.accent,
                Status::Error(_) => p.danger,
                _ if selected => p.accent,
                _ => p.muted,
            };
            let title = if !tab.title.is_empty() {
                tab.title.clone()
            } else if tab.target.is_empty() {
                format!("查询 {id}")
            } else {
                format!("查询 {id}   {}", tab.target)
            };
            row()
                .h(px(30.))
                .w(px(item_width))
                .rounded(px(7.))
                .when(selected, |b| b.bg(p.raised).shadow_sm())
                .text_color(tint)
                .child(
                    div()
                        .id(("tab", id))
                        .tooltip(full_name(
                            if tab.title.is_empty() || tab.target.is_empty() {
                                title.replace(',', ",\n")
                            } else {
                                format!("{title}\n{}", tab.target.replace(',', ",\n"))
                            },
                        ))
                        .flex()
                        .items_center()
                        .h_full()
                        .pl(px(10.))
                        .gap(px(6.))
                        .min_w_0()
                        .flex_1()
                        .cursor_pointer()
                        .hover(move |b| b.text_color(p.accent))
                        .when(tab.pending.is_some(), |b| b.child(I::Loader))
                        .when(matches!(tab.state, Status::Error(_)), |b| b.child("!"))
                        .child(
                            div()
                                .truncate()
                                .when(selected, |b| b.font_weight(FontWeight::SEMIBOLD))
                                .child(title),
                        )
                        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                        .on_click(cx.listener(move |s, _, w, cx| s.activate(id, w, cx))),
                )
                .child(
                    row()
                        .id(("close-tab", id))
                        .size(px(25.))
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .text_color(p.muted)
                        .hover(move |b| b.bg(p.soft).text_color(p.danger))
                        .child(I::Close)
                        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                        .on_click(cx.listener(move |s, _, w, cx| s.request_close(id, w, cx))),
                )
        }))
        .child(
            p.button("new-tab")
                .child(I::Plus)
                .text_color(p.accent)
                .on_click(cx.listener(|s, _, w, cx| s.add_tab(w, cx))),
        )
        .child(spacer())
        .when(overflow, |b| {
            b.child(
                p.button("previous")
                    .child(I::ChevronLeft)
                    .on_click(cx.listener(|s, _, w, cx| s.cycle(true, w, cx))),
            )
            .child(
                p.button("next")
                    .child(I::ChevronRight)
                    .on_click(cx.listener(|s, _, w, cx| s.cycle(false, w, cx))),
            )
        })
    }

    fn query(&self, p: Palette, height: f32, width: f32, cx: &mut Context<Self>) -> Div {
        let snapshot = self
            .tab()
            .pending
            .as_ref()
            .and_then(|job| job.snapshot.as_ref());
        let bar = self.tools(p, width, cx);
        // Keep keyboard focus attached while a sort or refresh replaces the table.
        let mut result = div()
            .track_focus(&self.tab().grid_focus)
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(p.raised);
        if matches!(self.tab().state, Status::Success | Status::Partial) {
            result = result.child(self.tab().grid.render(
                cx,
                p,
                width,
                self.tab(),
                self.display,
                self.mono,
            ))
        } else {
            result = result.child(self.query_feedback(p, width, cx));
        }
        if self.tab().browse.is_some() {
            return column()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(self.tab_bar(width, p, cx))
                .child(bar)
                .children(self.source_bar(p, width, cx))
                .children(self.filters(p, width, cx))
                .child(result);
        }
        column()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                column()
                    .h(px((height * self.layout.split).max(122.)))
                    .flex_none()
                    .bg(p.raised)
                    .child(self.tab_bar(width, p, cx))
                    .child(bar)
                    .when_some(self.tab().preview_count,|d,n|d.child(div().px(px(9.)).text_size(px(12.)).text_color(p.muted)
                        .child(format!("浏览请求含 minExactCount = {n}。单独运行此查询时，计数跟随服务端。"))))
                    .child(
                        div()
                            .font_family(self.mono)
                            .text_size(px(14.))
                            .flex_1()
                            .min_h_0()
                            .pt(px(6.))
                            .child(
                                Editor::new(snapshot.unwrap_or(&self.tab().editor))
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
        self.modal_composing(w, cx)
            || self.tab().cells.composing(cx)
            || self
                .calendar
                .as_ref()
                .is_some_and(|date| date.composing(cx))
            || self.tab().editor.read(cx).is_composing()
            || self.tab().browse.as_ref().is_some_and(|b| b.composing(cx))
            || [
                &self.active().search,
                &self.tab().filter,
                &self.active().alias,
                &self.active().url,
                &self.active().port,
                &self.active().path,
                &self.active().user,
                &self.active().password,
            ]
            .iter()
            .any(|field| field.read(cx).is_composing() && field.focus_handle(cx).is_focused(w))
    }

    // Accept the selected name before a single-line Enter propagates and
    // replaces the selection. Keep IME conversion out of target selection.
    fn target_enter(&mut self, action: &Enter, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            self.guard_composition(action, w, cx);
        } else if self.calendar.is_some() {
            self.apply_dates(w, cx);
            cx.stop_propagation();
            w.prevent_default();
        } else if self.menu_key("enter", w, cx) {
            cx.stop_propagation();
            w.prevent_default();
        } else if !action.secondary
            && !action.shift
            && self.tab().browse.as_ref().is_some_and(|b| b.focused(w, cx))
        {
            self.apply_filters(w, cx);
            cx.stop_propagation();
            w.prevent_default();
        } else if !action.secondary
            && !action.shift
            && self.active().form
            && self.active().form_mode == FormMode::Password
            && self.active().password.focus_handle(cx).is_focused(w)
        {
            cx.stop_propagation();
            w.prevent_default();
            self.unlock_profile(w, cx);
        } else if !action.secondary
            && !action.shift
            && self.active().live()
            && self.active().search.focus_handle(cx).is_focused(w)
        {
            cx.stop_propagation();
            w.prevent_default();
            self.open_known_resource(w, cx);
        }
    }

    fn guard_composition<A>(&mut self, _: &A, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            cx.stop_propagation();
            w.prevent_default();
        }
    }
    fn shortcut(&mut self, ev: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &ev.keystroke;
        if self.composing(w, cx) {
            if key.key == "enter"
                || (key.modifiers.control
                    && matches!(
                        key.key.as_str(),
                        "tab" | "t" | "w" | "f" | "n" | "pageup" | "pagedown"
                    ))
            {
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        if self.panel.is_some() {
            if key.key == "escape" && !ev.is_held {
                if self.panel.as_ref().is_some_and(|p| p.busy()) {
                    self.stop_modal(cx)
                } else {
                    self.close_panel(w, cx);
                }
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        if self.calendar.is_some() {
            if key.key == "escape" {
                self.cancel_dates(w, cx);
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        if self.menu_key(&key.key, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if let Some(Close::Reset(_)) = self.confirm {
            if key.key == "escape" || key.key == "enter" && self.keep_focus.is_focused(w) {
                self.keep_open(w, cx);
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        if self.cell_key(ev, w, cx) || self.grid_key(ev, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        match key.key.as_str() {
            "home" if key.modifiers.alt && !key.modifiers.control => self.go_home(w, cx),
            "w" if key.modifiers.control && self.home => self.close_home(w, cx),
            "escape"
                if self.active().form
                    && self.active().handshake.is_none()
                    && !self.home
                    && self.confirm.is_none() =>
            {
                self.go_home(w, cx)
            }
            "," if key.modifiers.control => self.open_panel(Page::Preferences, w, cx),
            "f1" => self.open_panel(Page::Preferences, w, cx),
            "l" if key.modifiers.control && !key.modifiers.alt && !key.modifiers.shift => {
                self.locate_target(w, cx)
            }
            "k" if key.modifiers.control => self.open_panel(Page::Library, w, cx),
            "s" if key.modifiers.control => self.open_panel(Page::Records, w, cx),
            "q" if key.modifiers.alt => self.open_panel(Page::Builder, w, cx),
            "m" if key.modifiers.alt => self.open_panel(Page::Resources, w, cx),
            "t" | "w" | "tab" | "n" | "pageup" | "pagedown"
                if key.modifiers.control && !key.modifiers.alt =>
            {
                if !ev.is_held {
                    match key.key.as_str() {
                        "n" => self.new_form(w, cx),
                        "pageup" | "pagedown" => self.cycle_connection(key.key == "pageup", w, cx),
                        "t" => self.add_tab(w, cx),
                        "w" => self.request_close(self.tab().id, w, cx),
                        _ => self.cycle(key.modifiers.shift, w, cx),
                    }
                }
            }
            "f" if key.modifiers.control && key.modifiers.shift => self.edit_json(None, w, cx),
            "enter" if key.modifiers.control => {
                if !ev.is_held {
                    self.run(w, cx)
                }
            }
            "escape" | "." if key.key == "escape" || key.modifiers.control => {
                if self.confirm.is_some() {
                    self.keep_open(w, cx);
                } else if self.active().handshake.is_some() {
                    self.stop_handshake(cx)
                } else if self.tab().pending.is_some() {
                    self.stop(w, cx)
                } else if self.tab().cells.details && self.tab().grid.table_available() {
                    self.show_details(false, w, cx)
                } else {
                    self.tab_mut().drawer = false;
                    if self.tab().browse.is_some() {
                        self.tab().grid_focus.focus(w, cx);
                    } else {
                        self.tab().editor.update(cx, |e, cx| e.focus(w, cx));
                    }
                    cx.notify();
                }
            }
            "f" if key.modifiers.alt => self.fields_panel(true, w, cx),
            "end" | "home"
                if key.modifiers.control
                    && key.modifiers.alt
                    && self.tab().state == Status::Success =>
            {
                let end = self.tab().grid.payload()["hits"]
                    .as_array()
                    .map_or(0, |h| h.len().saturating_sub(1));
                self.tab_mut()
                    .grid
                    .scroll_to(if key.key == "home" { 0 } else { end });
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
        #[cfg(feature = "probe")]
        studio::driver::clear();
        self.prepare_loading_editor(w, cx);
        self.sync_cell(w, cx);
        let p = Palette::new(Theme::global(cx).is_dark());
        let width = f32::from(w.viewport_size().width);
        let strip = if self.spaces.len() > 1 { 38. } else { 0. };
        let height = f32::from(w.viewport_size().height) - 66. - strip;
        let cap = (width / 3.).clamp(184., 380.);
        let center = width
            - if self.active().hide_left {
                0.
            } else {
                self.layout.left.min(cap) + 4.
            }
            - if self.home
                || self.tab().favorites
                || self.active().form
                || narrow(w)
                || self.active().hide_right
            {
                0.
            } else {
                self.layout.right.min(cap) + 4.
            };
        let login = self.active().form_mode == FormMode::Password
            || (self.active().form_mode == FormMode::Opening && self.active().handshake.is_some());
        let drawer = !self.tab().favorites && narrow(w) && self.tab().drawer;
        // If resizing hid the focused field panel, keep keyboard events
        // on the active tab instead of a detached input.
        if !self.tab().favorites
            && (if narrow(w) {
                !drawer
            } else {
                self.active().hide_right
            })
            && self.tab().filter.focus_handle(cx).is_focused(w)
        {
            if self.tab().browse.is_some() {
                self.active().search.update(cx, |e, cx| e.focus(w, cx))
            } else {
                self.tab().displayed().update(cx, |e, cx| e.focus(w, cx))
            }
        }
        let text = match self.tab().state {
            Status::Running if self.tab().stopping() => "正在停止…",
            Status::Idle if self.tab().waiting() => "等待查询",
            Status::Idle => "就绪",
            Status::Running => "查询中",
            Status::Success => "已完成",
            Status::Partial => "结果可能不完整",
            Status::Cancelled => "已停止",
            Status::Error(_) => "查询失败",
        };
        let footer = row()
            .h(px(24.))
            .gap(px(18.))
            .px(px(15.))
            .border_t_1()
            .border_color(p.border)
            .bg(p.surface)
            .text_color(p.muted)
            .text_size(px(12.))
            .child(
                bold(text).text_color(if matches!(self.tab().state, Status::Error(_)) {
                    p.danger
                } else {
                    p.accent
                }),
            )
            .when(self.tab().state == Status::Success, |b| {
                b.child(format!(
                    "服务端 {} ms      客户端 {} ms",
                    self.tab().grid.payload()["took"],
                    self.tab().elapsed
                ))
            })
            .child(spacer())
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(if !self.shelf.warning.is_empty() {
                        self.shelf.warning.clone()
                    } else if !self.active().draft_warning.is_empty() {
                        self.active().draft_warning.clone()
                    } else if self.tab().cells.has_changes() && self.tab().state != Status::Success
                    {
                        "有本地副本，未写入服务器".into()
                    } else if self.tab().grid.payload()["integerText"] == true {
                        "表格中的大整数按文本显示，JSON 保留原值".into()
                    } else if !self.shelf.note.is_empty() {
                        self.shelf.note.clone()
                    } else if !self.home && self.tab().copied_request {
                        "已复制本次查询，未运行。未应用的修改不会带入。".into()
                    } else if self.owner(cx).is_some() {
                        "本机连接".to_owned()
                    } else {
                        "临时连接".to_owned()
                    }),
            )
            .when_some(self.active().tray_label(), |b, label| {
                b.child(
                    p.button("open-transfer")
                        .h(px(24.))
                        .bg(p.soft)
                        .text_color(p.accent)
                        .child(label)
                        .on_click(cx.listener(|s, _, w, cx| s.open_panel(Page::Transfer, w, cx))),
                )
                .when(self.active().transferring(), |b| {
                    b.child(
                        p.button("cancel-transfer")
                            .h(px(24.))
                            .text_color(p.danger)
                            .child("停止传输")
                            .on_click(cx.listener(|s, _, _, cx| s.stop_background(cx))),
                    )
                })
            });
        #[cfg(feature = "probe")]
        let footer = match self.probe.as_ref().map(|p| p.input_step) {
            Some(step @ 1..=4) => {
                let help = [
                    "1 / 4   在空引号中输入 beijing，观察候选窗，停一秒再选「北京」",
                    "2 / 4   已收到「北京」，请按一次 Ctrl+Z 撤销",
                    "3 / 4   再次输入 beijing，停一秒再选「北京」",
                    "4 / 4   已再次收到「北京」，请按一次 Ctrl+Enter 运行",
                ];
                row()
                    .h(px(30.))
                    .justify_center()
                    .bg(p.soft)
                    .text_color(p.accent)
                    .child(help[step - 1])
            }
            _ => footer,
        };
        #[cfg(feature = "probe")]
        self.observe_render(w, cx);
        if self.exit.is_some() {
            return self.exit_prompt(p, cx);
        }
        if self.panel.is_some() && !self.sheet {
            return self
                .panel_view(p, w, cx)
                .capture_action(cx.listener(Self::guard_composition::<Enter>))
                .capture_action(cx.listener(Self::guard_composition::<Escape>))
                .capture_action(cx.listener(Self::guard_composition::<Search>))
                .capture_action(cx.listener(Self::guard_composition::<Replace>))
                .capture_key_down(cx.listener(Self::shortcut));
        }
        column()
            .size_full()
            .font_family(self.ui_font)
            .text_size(px(13.))
            .text_color(p.ink)
            .bg(p.surface)
            .map(|b| self.menu_events(b, cx))
            // Bound Kit actions run before the raw key listener and may
            // otherwise unmark text or send focus to a search popup.
            .capture_action(cx.listener(Self::target_enter))
            .capture_action(cx.listener(|s, _: &Escape, w, cx| {
                if !s.composing(w, cx) && s.calendar.is_some() {
                    s.cancel_dates(w, cx);
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                if !s.composing(w, cx) && s.confirm.is_some() {
                    s.keep_open(w, cx);
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                if s.composing(w, cx) || s.menu_key("escape", w, cx) {
                    cx.stop_propagation();
                    w.prevent_default();
                }
            }))
            .capture_action(
                cx.listener(|s, _: &gpui_component::input::MoveDown, w, cx| {
                    if !s.composing(w, cx) && s.menu_key("down", w, cx) {
                        cx.stop_propagation();
                        w.prevent_default();
                    }
                }),
            )
            .capture_action(cx.listener(|s, _: &gpui_component::input::MoveUp, w, cx| {
                if !s.composing(w, cx) && s.menu_key("up", w, cx) {
                    cx.stop_propagation();
                    w.prevent_default();
                }
            }))
            .capture_action(cx.listener(Self::guard_composition::<Search>))
            .capture_action(cx.listener(Self::guard_composition::<Replace>))
            .capture_key_down(cx.listener(Self::shortcut))
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    if s.layout.drag.take().is_some() {
                        s.save_split(cx);
                    }
                    s.tab_mut().grid.drag_column(None);
                    s.tab_mut().cells.drag = None;
                    return;
                }
                if let Some((origin, initial)) = s.tab().cells.drag {
                    s.tab_mut().cells.height = (initial + origin - f32::from(e.position.y))
                        .clamp(112., (height - 160.).max(112.));
                    cx.notify();
                    return;
                }
                if s.tab_mut().grid.drag_column(Some(e.position.x.into())) {
                    cx.notify();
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
                            ((f32::from(e.position.y) - 56. - strip) / height).clamp(0.24, 0.76)
                    }
                    None => return,
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    if s.layout.drag.take().is_some() {
                        s.save_split(cx);
                    }
                    s.tab_mut().grid.drag_column(None);
                    s.tab_mut().cells.drag = None;
                }),
            )
            .when(strip > 0., |b| b.child(self.connection_bar(width, p, cx)))
            .child(self.header(p, w, cx))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .when(!self.active().hide_left, |d| {
                        d.child(self.library_tree(p, cx).w(px(self.layout.left.min(cap))))
                            .child(self.sash(Pane::Left, p, cx))
                    })
                    .child(if self.home || self.active().form {
                        self.dashboard(p, center, cx)
                    } else if self.tab().favorites {
                        self.saved(p, center, cx)
                    } else {
                        self.query(p, height, center, cx)
                    })
                    .when(
                        !self.home
                            && !self.active().form
                            && !self.tab().favorites
                            && !narrow(w)
                            && !self.active().hide_right,
                        |d| {
                            d.child(self.sash(Pane::Right, p, cx))
                                .child(self.mapping(p, cx).w(px(self.layout.right.min(cap))))
                        },
                    )
                    .when(drawer && !self.home && !self.active().form, |d| {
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
                    })
                    .when(self.active().form && !self.home, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .occlude()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgba(0x15182055))
                                .child(
                                    column()
                                        .w(px(if login { 420. } else { 584. }))
                                        .max_w(relative(0.98))
                                        .h(relative(0.94))
                                        .max_h(px(if login {
                                            if self.active().handshake.is_some() {
                                                194.
                                            } else {
                                                298.
                                            }
                                        } else if self.active().basic || self.active().path_visible
                                        {
                                            650.
                                        } else {
                                            540.
                                        }))
                                        .rounded(px(16.))
                                        .shadow_lg()
                                        .bg(p.raised)
                                        .child(
                                            row()
                                                .h(px(46.))
                                                .px(px(16.))
                                                .border_b_1()
                                                .border_color(p.border)
                                                .child(
                                                    bold(if login {
                                                        if self.active().handshake.is_some() {
                                                            "正在连接"
                                                        } else {
                                                            "输入密码"
                                                        }
                                                    } else if self.active().engine_bound() {
                                                        "连接设置"
                                                    } else {
                                                        "新建连接"
                                                    })
                                                    .text_size(px(15.)),
                                                )
                                                .child(spacer())
                                                .child(
                                                    p.button("cancel-form")
                                                        .child(I::Close)
                                                        .on_click(cx.listener(|s, _, w, cx| {
                                                            s.go_home(w, cx)
                                                        })),
                                                ),
                                        )
                                        .child(div().flex_1().min_h_0().child(if login {
                                            self.unlock_view(p, cx)
                                        } else {
                                            self.connection_form(p, cx).bg(p.raised)
                                        })),
                                ),
                        )
                    }),
            )
            .child(footer)
            .children(self.choice_view(p, cx))
            .children(self.date_view(p, cx))
            .when(self.sheet && self.panel.is_some(), |d| {
                d.relative().child(
                    self.settings_sheet(p, cx)
                        .track_focus(self.panel.as_ref().unwrap().display_focus()),
                )
            })
    }
}
