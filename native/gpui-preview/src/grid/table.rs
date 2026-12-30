use super::*;
use crate::QueryTab;
use gpui_component::IconName as I;

struct Column<'a> {
    name: &'a str,
    index: usize,
    fixed: bool,
}

impl<'a> Column<'a> {
    fn regular(name: &'a str, index: usize) -> Self {
        Self {
            name,
            index,
            fixed: false,
        }
    }
    fn pinned(name: &'a str, index: usize) -> Self {
        Self {
            name,
            index,
            fixed: true,
        }
    }
}

impl Grid {
    fn heading(
        &self,
        column: Column<'_>,
        tab: &QueryTab,
        show_types: bool,
        p: Palette,
        mono: &'static str,
        cx: &Context<Workbench>,
    ) -> Stateful<Div> {
        let Column { name, index, fixed } = column;
        let id = name == "_id";
        let active = self
            .selection
            .as_ref()
            .is_some_and(|s| !s.whole && s.key == name);
        let kind = if show_types { tab.field_type(name) } else { "" };
        let sortable = !self.incomplete() && tab.kind(name).sortable(name);
        let ordered = self.order.key == name;
        let next = next_header_order(ordered, self.order.desc);
        let key = name.to_owned();
        let menu_key = key.clone();
        let keyboard_menu = menu_key.clone();
        let trigger = crate::Trigger::default();
        let icon = if !ordered {
            I::ChevronsUpDown
        } else if self.order.desc {
            I::ArrowDown
        } else {
            I::ArrowUp
        };
        let width = if id {
            ID_WIDTH
        } else {
            self.width(name) - if fixed { 0. } else { 6. }
        };
        let label = if id && self.solr { "主键" } else { name };
        let label = label.to_owned();
        let tip = if sortable {
            let scope = if tab.browse.is_some() {
                ""
            } else {
                "仅当前页，"
            };
            format!("{name} · {scope}单击切换排序，右键选择方向")
        } else {
            name.to_owned()
        };

        let title = div()
            .flex()
            .items_center()
            .gap(px(3.))
            .child(div().min_w_0().truncate().child(label))
            .when(sortable, |b| {
                b.child(
                    div()
                        .flex_none()
                        .text_color(if ordered { p.accent } else { p.muted })
                        .child(icon),
                )
            });
        div()
            .id((if fixed { "pinned-head" } else { "column-head" }, index))
            .relative()
            .h_full()
            .w(px(width))
            .flex_none()
            .flex()
            .flex_col()
            .justify_center()
            .px(px(8.))
            .when(fixed, |d| {
                d.bg(p.sidebar)
                    .occlude()
                    .border_r_1()
                    .border_color(p.border)
            })
            .when(active || ordered, |d| {
                d.bg(p.soft)
                    .text_color(p.accent)
                    .border_b_2()
                    .border_color(p.accent)
            })
            .child(title)
            .when(!kind.is_empty(), |b| {
                b.child(
                    div()
                        .font_family(mono)
                        .font_weight(FontWeight::NORMAL)
                        .text_size(px(11.))
                        .text_color(p.muted)
                        .truncate()
                        .child(kind.to_owned()),
                )
            })
            .when(sortable, |b| {
                b.tab_index(0)
                    .cursor_pointer()
                    .hover(move |b| b.bg(p.soft))
                    .focus_visible(move |b| b.bg(p.soft).text_color(p.accent))
                    .child(trigger.track())
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.header_sort(key.clone(), next, w, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, ev: &MouseDownEvent, w, cx| {
                            w.prevent_default();
                            cx.stop_propagation();
                            s.tab().grid_focus.focus(w, cx);
                            s.header_menu(
                                menu_key.clone(),
                                Bounds::new(ev.position, Size::default()),
                                cx,
                            );
                        }),
                    )
                    .on_key_down(cx.listener(move |s, ev: &KeyDownEvent, w, cx| {
                        let stroke = &ev.keystroke;
                        if header_menu_key(
                            &stroke.key,
                            stroke.modifiers.shift,
                            stroke.modifiers.control,
                            stroke.modifiers.alt,
                        ) {
                            w.prevent_default();
                            cx.stop_propagation();
                            s.tab().grid_focus.focus(w, cx);
                            s.header_menu(
                                keyboard_menu.clone(),
                                Bounds::new(trigger.bounds().bottom_left(), Size::default()),
                                cx,
                            );
                        }
                    }))
            })
            .aria_label(tip)
    }

    fn header(
        &self,
        p: Palette,
        cx: &Context<Workbench>,
        tab: &QueryTab,
        show_types: bool,
        mono: &'static str,
    ) -> Div {
        div()
            .relative()
            .flex()
            .items_center()
            .flex_none()
            .h(px(if !show_types || tab.schema.is_null() {
                32.
            } else {
                45.
            }))
            .border_b_1()
            .border_color(p.border)
            .bg(p.sidebar)
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.muted)
            .child(div().flex_none().w(px(GUTTER)))
            .child(self.heading(Column::regular("_id", 0), tab, show_types, p, mono, cx))
            .children(self.columns.iter().enumerate().map(|(i, name)| {
                let handle = div().id(("resize-column", i));
                #[cfg(feature = "probe")]
                let handle = crate::studio::driver::mark(handle, &("resize-column", i).into());
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .h_full()
                    .child(self.heading(Column::regular(name, i + 1), tab, show_types, p, mono, cx))
                    .child(
                        handle
                            .cursor(CursorStyle::ResizeColumn)
                            .w(px(6.))
                            .h_full()
                            .flex_none()
                            .hover(move |d| d.bg(p.accent))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |s, ev: &MouseDownEvent, w, cx| {
                                    let g = &mut s.tab_mut().grid;
                                    if let Some(k) = g.columns.get(i) {
                                        if ev.click_count == 2 {
                                            g.prefs.reset_width(k);
                                        } else {
                                            g.resize = Some((i, ev.position.x.into(), g.width(k)));
                                        }
                                    }
                                    w.prevent_default();
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            ),
                    )
            }))
            .children(self.frozen().enumerate().map(|(i, (key, x))| {
                self.heading(Column::pinned(key, i), tab, show_types, p, mono, cx)
                    .absolute()
                    .left(px(x))
                    .top_0()
            }))
            .child(self.gutter(p, false, false))
    }

    fn gutter(&self, p: Palette, selected: bool, whole: bool) -> Div {
        div()
            .absolute()
            .top_0()
            .left(-self.viewport.x.offset().x)
            .w(px(GUTTER))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .border_r_1()
            .border_color(p.border)
            .bg(if whole {
                if p.raised.r > 0.5 {
                    rgb(0xb8cbf2)
                } else {
                    rgb(0x365b8d)
                }
            } else if selected {
                p.soft
            } else {
                p.sidebar
            })
            .when(selected, |d| d.border_l_2().border_color(p.accent))
    }

    fn table_cell(
        &self,
        index: usize,
        column: Column<'_>,
        tab: &QueryTab,
        p: Palette,
        cx: &Context<Workbench>,
    ) -> Stateful<Div> {
        let Column {
            name: key,
            index: col,
            fixed,
        } = column;
        let value = self.cell(index, key);
        let text = if key == "_id" && value.is_none_or(Value::is_null) {
            "查看详情".to_owned()
        } else {
            format_cell(value)
        };
        let selected = self.selection.as_ref().filter(|s| s.index == index);
        let active = selected.is_some_and(|s| !s.whole && s.key == key);
        let marker = tab.cells.mark(self, index, key);
        let name = key.to_owned();
        let right = name.clone();
        let width = if key == "_id" {
            ID_WIDTH
        } else {
            self.width(key)
        };
        let cell = div()
            .id((if fixed { "pinned-cell" } else { "value-cell" }, col))
            .relative()
            .w(px(width))
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .px(px(9.))
            .border_r_1()
            .border_color(p.border)
            .overflow_hidden()
            .cursor_pointer();
        #[cfg(feature = "probe")]
        let cell = if key == "_id" {
            crate::studio::driver::mark(cell, &("result-row", index).into())
        } else {
            cell
        };
        let mut cell = cell
            .when(fixed, |d| {
                d.occlude()
                    .bg(if selected.is_some() { p.soft } else { p.raised })
            })
            .when(key == "_id", |d| {
                d.font_family("Consolas")
                    .text_color(p.accent)
                    .tab_index(0)
                    .aria_label(format!("查看记录详情 {text}"))
                    .focus_visible(move |b| b.bg(p.soft).border_1().border_color(p.accent))
                    .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                        if !e.keystroke.modifiers.control
                            && matches!(e.keystroke.key.as_str(), "enter" | "space" | " ")
                        {
                            cx.stop_propagation();
                            w.prevent_default();
                            s.select_grid(index, Some("_id"), w, cx);
                            s.show_details(true, w, cx);
                        }
                    }))
            })
            .when(value.is_none_or(Value::is_null), |d| d.text_color(p.muted))
            .when(active, |d| {
                d.bg(p.soft)
                    .border_1()
                    .border_color(p.accent)
                    .child(self.active_anchor.track())
            })
            .when_some(marker, |d, dirty| {
                d.child(
                    div()
                        .absolute()
                        .right(px(2.))
                        .top(px(2.))
                        .size(px(6.))
                        .rounded_full()
                        .bg(if dirty { rgb(0xf29b26) } else { rgb(0x17ac89) }),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, ev: &MouseDownEvent, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    s.select_grid(index, Some(&name), w, cx);
                    if name == "_id" {
                        s.show_details(true, w, cx);
                    } else if ev.click_count == 2 {
                        s.show_cell(true, w, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, ev: &MouseDownEvent, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    s.select_grid(index, Some(&right), w, cx);
                    s.grid_menu(Bounds::new(ev.position, Size::default()), cx);
                }),
            );
        if key == "status" && matches!(text.as_str(), "failed" | "paid" | "pending" | "cancelled") {
            let color = match text.as_str() {
                "failed" => p.danger,
                "pending" => rgb(0xbd790e),
                "cancelled" => p.muted,
                _ => p.accent,
            };
            cell = cell.px_0().justify_center().text_color(color).child(
                div()
                    .flex()
                    .gap(px(5.))
                    .items_center()
                    .rounded_full()
                    .px(px(8.))
                    .bg(Rgba { a: 0.10, ..color })
                    .child(div().size(px(5.)).rounded_full().bg(color))
                    .child(text),
            );
        } else {
            cell = cell.child(div().flex_1().min_w_0().truncate().child(text));
        }
        cell
    }

    fn row_target(target: Stateful<Div>, index: usize, cx: &Context<Workbench>) -> Stateful<Div> {
        target
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    s.select_grid(index, None, w, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, ev: &MouseDownEvent, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    s.select_grid(index, None, w, cx);
                    s.grid_menu(Bounds::new(ev.position, Size::default()), cx);
                }),
            )
    }

    fn row(
        &self,
        at: usize,
        p: Palette,
        density: usize,
        tab: &QueryTab,
        cx: &Context<Workbench>,
    ) -> Stateful<Div> {
        let index = self.source_index(at);
        let selected = self.selection.as_ref().filter(|s| s.index == index);
        let whole = selected.is_some_and(|s| s.whole);
        let bg = if whole {
            if p.raised.r > 0.5 {
                rgb(0xcddffc)
            } else {
                rgb(0x284976)
            }
        } else if selected.is_some() {
            p.soft
        } else if at.is_multiple_of(2) {
            p.raised
        } else {
            p.surface
        };
        // The pinned gutter has its own hit box above horizontally scrolled cells.
        Self::row_target(div().id(("hit", index)), index, cx)
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(px([25., 30., 38.][density]))
            .child(
                div()
                    .id("row-body")
                    .flex()
                    .flex_none()
                    .h_full()
                    .items_center()
                    .border_b_1()
                    .border_color(p.border)
                    .bg(bg)
                    .when(selected.is_none(), |b| b.hover(move |s| s.bg(p.soft)))
                    .child(div().flex_none().w(px(GUTTER)))
                    .child(self.table_cell(index, Column::regular("_id", 0), tab, p, cx))
                    .children(self.columns.iter().enumerate().map(|(i, key)| {
                        self.table_cell(index, Column::regular(key, i + 1), tab, p, cx)
                    })),
            )
            .children(self.frozen().enumerate().map(|(i, (key, x))| {
                self.table_cell(index, Column::pinned(key, i), tab, p, cx)
                    .absolute()
                    .top_0()
                    .left(px(x))
            }))
            .child(Self::row_target(
                self.gutter(p, selected.is_some(), whole)
                    .id("row-selector")
                    .aria_label("选择整行")
                    .cursor_pointer()
                    .occlude()
                    .when(whole, |d| d.child(self.active_anchor.track())),
                index,
                cx,
            ))
    }

    pub(super) fn table(
        &self,
        cx: &Context<Workbench>,
        p: Palette,
        tab: &QueryTab,
        show_types: bool,
        mono: &'static str,
        density: usize,
    ) -> Div {
        let width = GUTTER + ID_WIDTH + self.columns.iter().map(|k| self.width(k)).sum::<f32>();
        let list = uniform_list(
            ("hits", tab.id),
            hits(&self.payload).len(),
            cx.processor(move |s, range: Range<usize>, _, cx| {
                s.tab_mut().grid.visible = range.clone();
                range
                    .map(|index| s.tab().grid.row(index, p, density, s.tab(), cx))
                    .collect()
            }),
        )
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .flex_1()
        .min_h_0()
        .w_full()
        .track_scroll(&self.viewport.y);
        self.viewport.frame(
            "table-scroll",
            width,
            div()
                .child(self.header(p, cx, tab, show_types, mono))
                .child(list),
        )
    }
}

fn next_header_order(ordered: bool, desc: bool) -> Option<bool> {
    if !ordered {
        Some(false)
    } else if !desc {
        Some(true)
    } else {
        None
    }
}

fn header_menu_key(key: &str, shift: bool, control: bool, alt: bool) -> bool {
    !control && !alt && ((key == "f10" && shift) || key == "menu")
}

#[cfg(test)]
mod tests {
    use super::{header_menu_key, next_header_order};

    #[test]
    fn header_click_cycles_once_through_ascending_descending_and_clear() {
        assert_eq!(next_header_order(false, false), Some(false));
        assert_eq!(next_header_order(true, false), Some(true));
        assert_eq!(next_header_order(true, true), None);
    }

    #[test]
    fn shift_f10_or_menu_opens_header_sort() {
        assert!(header_menu_key("f10", true, false, false));
        assert!(header_menu_key("menu", false, false, false));
        assert!(!header_menu_key("enter", false, false, false));
        assert!(!header_menu_key("space", false, false, false));
        assert!(!header_menu_key("f10", false, false, false));
        assert!(!header_menu_key("f10", true, true, false));
        assert!(!header_menu_key("menu", false, false, true));
    }
}
