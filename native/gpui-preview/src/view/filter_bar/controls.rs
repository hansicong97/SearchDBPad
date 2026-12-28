use super::*;
use crate::choices::ChoiceKind;

#[derive(Clone, Copy)]
enum Part {
    Field(usize),
    Sort,
    Low(usize),
    High(usize),
}

impl Workbench {
    // Operator and date buttons do not focus a condition's text input.
    fn remember_filter_row(&mut self, i: usize) {
        if let Some(b) = &mut self.tab_mut().browse {
            b.editing = b.rows.get(i).map(|r| r.field.entity_id());
        }
    }

    fn filter_choices(
        &mut self,
        part: Part,
        anchor: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing(w, cx) {
            return;
        }
        let Some(b) = &self.tab().browse else {
            return;
        };
        let (input, options, caption, kind) = match part {
            Part::Field(_) | Part::Sort => {
                let sort = matches!(part, Part::Sort);
                let input = match part {
                    Part::Field(i) => b.rows[i].field.clone(),
                    _ => b.sort.clone(),
                };
                let selected = input.read(cx).value();
                let options = self
                    .tab()
                    .candidates(sort, self.active().engine == 2)
                    .into_iter()
                    .map(|(name, kind)| {
                        let checked = selected == name;
                        Choice::new(name.clone(), move |s, w, cx| {
                            if let Part::Field(i) = part {
                                s.choose_field(i, &name, w, cx);
                            } else if let Some(b) = &mut s.tab_mut().browse {
                                b.sort.update(cx, |e, cx| e.set_value(name, w, cx));
                                b.error.clear();
                            }
                        })
                        .checked(checked)
                        .hint(kind)
                    })
                    .collect::<Vec<_>>();
                (
                    input,
                    options,
                    if sort { "排序字段" } else { "筛选字段" },
                    ChoiceKind::Field,
                )
            }
            Part::Low(i) | Part::High(i) => {
                let Some(row) = b.rows.get(i) else {
                    return;
                };
                let input = if matches!(part, Part::Low(_)) {
                    row.low.clone()
                } else {
                    row.high.clone()
                };
                let key = row.field.read(cx).value();
                let kind = self.tab().kind(key.trim());
                let values = if kind == Kind::Boolean {
                    vec!["true".into(), "false".into()]
                } else {
                    self.tab().grid.page_values(key.trim())
                };
                let options = values
                    .into_iter()
                    .map(|value| {
                        let field = input.clone();
                        let checked = field.read(cx).value() == value;
                        Choice::new(value.clone(), move |s, w, cx| {
                            field.update(cx, |e, cx| e.set_value(value, w, cx));
                            if let Some(b) = &mut s.tab_mut().browse {
                                b.error.clear();
                            }
                        })
                        .checked(checked)
                    })
                    .collect();
                (
                    input,
                    options,
                    if kind == Kind::Boolean {
                        "布尔值"
                    } else {
                        "当前页的值"
                    },
                    ChoiceKind::FilterValue,
                )
            }
        };
        let width = if kind == ChoiceKind::Field {
            260.
        } else {
            208.
        };
        self.dropdown(anchor, width, options, kind, cx);
        self.suggestions(&input, caption, w, cx);
    }

    fn combo(
        &self,
        input: &Entity<InputState>,
        label: &'static str,
        part: Part,
        width: f32,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let track = Trigger::default();
        let mouse = track.clone();
        let arrow = track.clone();
        let down = track.clone();
        div()
            .w(px(width))
            .min_w(px(76.))
            .relative()
            .child(track.track())
            .child(
                Input::new(input).aria_label(label).suffix(
                    div()
                        .id(("suggestions", input.entity_id()))
                        .cursor_pointer()
                        .text_color(p.muted)
                        .child(I::ChevronDown)
                        .on_mouse_down(MouseButton::Left, |_, w, cx| {
                            w.prevent_default();
                            cx.stop_propagation()
                        })
                        .on_click(cx.listener(move |s, _, w, cx| {
                            cx.stop_propagation();
                            s.filter_choices(part, arrow.bounds(), w, cx)
                        })),
                ),
            )
            // The suffix consumes its mouse-down. A text press reaches here
            // after the input has placed its caret or started a selection.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, _, w, cx| {
                    if s.choices.is_none() {
                        s.filter_choices(part, mouse.bounds(), w, cx);
                    }
                }),
            )
            .capture_action(
                cx.listener(move |s, _: &gpui_component::input::MoveDown, w, cx| {
                    if s.choices.is_none() && !s.composing(w, cx) {
                        cx.stop_propagation();
                        w.prevent_default();
                        s.filter_choices(part, down.bounds(), w, cx);
                        if matches!(part, Part::Low(_) | Part::High(_)) {
                            s.menu_key("down", w, cx);
                        }
                    }
                }),
            )
    }

    fn filter_row(
        &self,
        i: usize,
        row_input: &Condition,
        width: f32,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let b = self.tab().browse.as_ref().unwrap();
        if self.active().engine == 2 {
            return row()
                .gap(px(7.))
                .child("q")
                .child(
                    div()
                        .w(px(176.))
                        .child(Input::new(&row_input.field).aria_label("Solr 查询 q")),
                )
                .child("fq")
                .child(
                    div()
                        .w(px(176.))
                        .child(Input::new(&row_input.low).aria_label("Solr 筛选 fq")),
                );
        }
        let clause = row_input.clause(self.tab(), cx);
        let kind = clause.kind;
        let op = clause.op;
        let button = Trigger::default();
        let narrow = width < 640.;
        let operator = row()
            .id(("operator", i))
            .relative()
            .tab_index(0)
            .h(px(32.))
            .w(px(82.))
            .border_1()
            .border_color(p.border)
            .rounded(px(5.))
            .cursor_pointer()
            .bg(p.raised)
            .aria_label(op.label(kind))
            .px(px(8.))
            .hover(move |s| s.bg(p.soft))
            .child(button.track())
            .child(if kind == Kind::Date {
                op.label(kind)
            } else {
                op.symbol()
            })
            .child(spacer())
            .child(I::ChevronDown)
            .on_click(cx.listener(move |s, _, w, cx| {
                if s.composing(w, cx) {
                    return;
                }
                s.remember_filter_row(i);
                let items = kind
                    .operations()
                    .iter()
                    .copied()
                    .map(|next| {
                        Choice::new(next.label(kind), move |s, w, cx| {
                            if let Some(b) = &mut s.tab_mut().browse
                                && let Some(r) = b.rows.get_mut(i)
                            {
                                b.error.clear();
                                r.op = Some(next);
                                if next == Op::Exists {
                                    r.low.update(cx, |e, cx| e.set_value("", w, cx));
                                }
                                if next != Op::Between {
                                    r.high.update(cx, |e, cx| e.set_value("", w, cx));
                                }
                                if kind != Kind::Date && next != Op::Exists {
                                    r.low.update(cx, |e, cx| e.focus(w, cx));
                                }
                            }
                        })
                        .hint(next.symbol())
                        .checked(op == next)
                    })
                    .collect();
                s.dropdown(button.bounds(), 178., items, ChoiceKind::Dropdown, cx);
            }));
        let operand = if op == Op::Exists {
            div().w(px(122.)).child(
                Input::new(&row_input.low)
                    .disabled(true)
                    .aria_label("无需填值"),
            )
        } else if kind == Kind::Date {
            let trigger = Trigger::default();
            let range = op == Op::Between;
            let value = if clause.low.is_empty() {
                if range {
                    "选择时间范围".to_owned()
                } else {
                    "选择日期和时间".to_owned()
                }
            } else if range {
                format!(
                    "{} 至 {}",
                    dates::display(&clause.low),
                    dates::display(&clause.high)
                )
            } else {
                dates::display(&clause.low)
            };
            let low = row_input.low.clone();
            let high = range.then(|| row_input.high.clone());
            div()
                .w(px(if range {
                    (width - 430.).clamp(158., 354.)
                } else {
                    198.
                }))
                .child(
                    row()
                        .id(("date", i))
                        .relative()
                        .tab_index(0)
                        .aria_label("选择本地时间")
                        .w_full()
                        .h(px(32.))
                        .px(px(9.))
                        .gap(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .border_1()
                        .border_color(p.border)
                        .bg(p.raised)
                        .child(trigger.track())
                        .when(self.calendar.is_none(), |d| {
                            d.tooltip(full_name(value.clone()))
                        })
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .when(clause.low.is_empty(), |d| d.text_color(p.muted))
                                .child(value),
                        )
                        .child(I::Calendar)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if s.composing(w, cx) {
                                return;
                            }
                            s.remember_filter_row(i);
                            s.open_calendar(trigger.bounds(), low.clone(), high.clone(), w, cx)
                        })),
                )
        } else if op == Op::Between {
            let value_width = if narrow { 100. } else { 132. };
            row()
                .gap(px(5.))
                .child(self.combo(&row_input.low, "最小值", Part::Low(i), value_width, p, cx))
                .child("至")
                .child(self.combo(&row_input.high, "最大值", Part::High(i), value_width, p, cx))
        } else {
            self.combo(
                &row_input.low,
                "筛选值",
                Part::Low(i),
                if narrow { 116. } else { 170. },
                p,
                cx,
            )
        };
        row()
            .flex_wrap()
            .gap(px(6.))
            .child(div().w(px(30.)).text_color(p.muted).child(if i == 0 {
                "筛选"
            } else {
                "并且"
            }))
            .child(self.combo(
                &row_input.field,
                "筛选字段",
                Part::Field(i),
                if narrow { 128. } else { 166. },
                p,
                cx,
            ))
            .child(operator)
            .child(operand)
            .when(i == 0 && b.rows.len() < 4, |r| {
                r.child(
                    p.button("more-filters")
                        .text_color(p.accent)
                        .aria_label("添加条件")
                        .child(I::Plus)
                        .when(!narrow, |d| d.child("添加条件"))
                        .on_click(cx.listener(|s, _, w, cx| {
                            if s.composing(w, cx) {
                                return;
                            }
                            if let Some(b) = &mut s.tab_mut().browse
                                && b.rows.len() < 4
                            {
                                let row = Condition::new(false, w, cx);
                                let field = row.field.clone();
                                b.rows.push(row);
                                b.editing = Some(field.entity_id());
                                field.update(cx, |e, cx| e.focus(w, cx));
                                b.error.clear();
                                cx.notify();
                            }
                        })),
                )
            })
            .when(i > 0, |r| {
                r.child(
                    div()
                        .id(("remove-condition", i))
                        .tab_index(0)
                        .cursor_pointer()
                        .aria_label("移除条件")
                        .child(I::Close)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if s.composing(w, cx) {
                                return;
                            }
                            if let Some(b) = &mut s.tab_mut().browse
                                && i < b.rows.len()
                            {
                                b.rows.remove(i);
                                b.error.clear();
                                cx.notify();
                            }
                        })),
                )
            })
    }

    pub(in crate::view) fn filters(
        &self,
        p: Palette,
        width: f32,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let b = self.tab().browse.as_ref().filter(|b| b.visible)?;
        let trigger = Trigger::default();
        let desc = b.desc;
        let pending = self.running().is_some();
        Some(
            div()
                .id("filter-rows")
                .flex_none()
                .max_h(px(242.))
                .overflow_y_scroll()
                .bg(p.surface)
                .child(
                    column()
                        .p(px(7.))
                        .gap(px(5.))
                        .children(
                            b.rows
                                .iter()
                                .enumerate()
                                .map(|(i, r)| self.filter_row(i, r, width, p, cx)),
                        )
                        .child(
                            row()
                                .flex_wrap()
                                .gap(px(6.))
                                .child(div().w(px(30.)).text_color(p.muted).child("排序"))
                                .child(self.combo(
                                    &b.sort,
                                    "排序字段",
                                    Part::Sort,
                                    if width < 640. { 128. } else { 166. },
                                    p,
                                    cx,
                                ))
                                .child(
                                    p.button("direction")
                                        .relative()
                                        .border_1()
                                        .border_color(p.border)
                                        .w(px(82.))
                                        .h(px(32.))
                                        .bg(p.raised)
                                        .child(trigger.track())
                                        .child(if desc { "降序" } else { "升序" })
                                        .child(spacer())
                                        .child(I::ChevronDown)
                                        .on_click(cx.listener(move |s, _, w, cx| {
                                            if s.composing(w, cx) {
                                                return;
                                            }
                                            let choices = [false, true]
                                                .into_iter()
                                                .map(|d| {
                                                    Choice::new(
                                                        if d { "降序" } else { "升序" },
                                                        move |s, _, _| {
                                                            if let Some(b) = &mut s.tab_mut().browse
                                                            {
                                                                b.desc = d;
                                                            }
                                                        },
                                                    )
                                                    .checked(d == desc)
                                                })
                                                .collect();
                                            s.dropdown(
                                                trigger.bounds(),
                                                108.,
                                                choices,
                                                ChoiceKind::Dropdown,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    p.primary_button("apply")
                                        .child(I::Check)
                                        .child("应用")
                                        .when(pending, |d| d.opacity(0.5))
                                        .on_click(
                                            cx.listener(|s, _, w, cx| s.apply_filters(w, cx)),
                                        ),
                                )
                                .child(
                                    p.button("reset")
                                        .child("重置")
                                        .when(pending, |d| d.opacity(0.5))
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            if s.composing(w, cx) || !s.can_run() {
                                                return;
                                            }
                                            let page = s.tab().browse.as_ref().unwrap().page;
                                            s.tab_mut().browse = Some(Browse::new(
                                                page,
                                                s.active().engine == 2,
                                                w,
                                                cx,
                                            ));
                                            s.apply_filters(w, cx)
                                        })),
                                )
                                .when(!b.error.is_empty(), |d| {
                                    d.child(div().text_color(p.danger).child(b.error.clone()))
                                })
                                .when(b.error.is_empty() && b.dirty(self.tab(), cx), |d| {
                                    d.child(
                                        div()
                                            .text_color(p.muted)
                                            .text_size(px(12.))
                                            .child("条件已修改，尚未应用"),
                                    )
                                }),
                        ),
                ),
        )
    }
}
