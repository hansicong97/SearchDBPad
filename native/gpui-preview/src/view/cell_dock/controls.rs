use super::*;
use crate::choices::ChoiceKind;

impl QueryTab {
    fn buffer_view(&self, buffer: &Buffer, p: Palette, kind: Kind, cx: &Context<Workbench>) -> Div {
        match buffer {
            Buffer::Text(field) => div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .font_family(if self.cells.hex {
                    "Consolas"
                } else {
                    "Microsoft YaHei UI"
                })
                .child(
                    Editor::new(field)
                        .h(relative(1.))
                        .appearance(false)
                        .bordered(false)
                        .readonly(!self.cells.editing)
                        .aria_label(if self.cells.editing {
                            "编辑值"
                        } else if self.cells.hex {
                            "十六进制值"
                        } else {
                            "单元格值"
                        }),
                ),
            Buffer::Input(field) => {
                let value = field.clone();
                let trigger = Trigger::default();
                let trigger_name = if kind == Kind::Date {
                    "选择日期和时间"
                } else {
                    "从当前页选择值"
                };
                div().flex_1().min_h_0().px(px(12.)).py(px(4.)).child(
                    row()
                        .relative()
                        .gap(px(6.))
                        .w(px(352.))
                        .max_w(relative(1.))
                        .child(trigger.track())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(field).aria_label("编辑值")),
                        )
                        .when(kind != Kind::Number, |r| {
                            r.child(
                                p.button("cell-choices")
                                    .aria_label(trigger_name)
                                    .border_1()
                                    .border_color(p.border)
                                    .child(if kind == Kind::Date {
                                        I::Calendar
                                    } else {
                                        I::ChevronDown
                                    })
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if s.composing(w, cx) {
                                            return;
                                        }
                                        if kind == Kind::Date {
                                            s.open_calendar(
                                                trigger.bounds(),
                                                value.clone(),
                                                None,
                                                w,
                                                cx,
                                            );
                                            return;
                                        }
                                        let tab = s.tab();
                                        let Some(sel) = tab.grid.selection.as_ref() else {
                                            return;
                                        };
                                        let values = if kind == Kind::Boolean {
                                            vec!["true".to_owned(), "false".to_owned()]
                                        } else {
                                            tab.grid.page_values(&sel.key)
                                        };
                                        let items = values
                                            .into_iter()
                                            .map(|v| {
                                                let field = value.clone();
                                                let checked = field.read(cx).value() == v;
                                                Choice::new(v.clone(), move |s, w, cx| {
                                                    field.update(cx, |e, cx| e.set_value(v, w, cx));
                                                    s.cell_change(cx);
                                                })
                                                .checked(checked)
                                            })
                                            .collect();
                                        s.dropdown(
                                            trigger.bounds(),
                                            270.,
                                            items,
                                            ChoiceKind::Cell,
                                            cx,
                                        );
                                        s.suggestions(
                                            &value,
                                            if kind == Kind::Boolean {
                                                "布尔值"
                                            } else {
                                                "当前页的值，可手动输入"
                                            },
                                            w,
                                            cx,
                                        );
                                    })),
                            )
                        }),
                )
            }
        }
    }

    pub(crate) fn cell_view(&self, p: Palette, width: f32, cx: &Context<Workbench>) -> Div {
        let d = &self.cells;
        let (Some(key), Some(buffer)) = (&d.shown, &d.buffer) else {
            return div();
        };
        let kind = self.kind(&key.field);
        let changed = d.edits.contains_key(key);
        let saved = d.drafts.contains_key(key);
        let inline = matches!(buffer, Buffer::Input(_));
        let compact = width < 690.;
        let grip = div()
            .id("cell-height")
            .h(px(7.))
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeRow)
            .bg(p.surface)
            .border_y_1()
            .border_color(p.border)
            .child(div().w(px(36.)).h(px(2.)).bg(p.muted).rounded_full())
            .hover(move |b| b.bg(p.soft))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    let d = &mut s.tab_mut().cells;
                    if e.click_count == 2 {
                        d.height = HEIGHT;
                        d.drag = None;
                    } else {
                        d.drag = Some((e.position.y.into(), d.height));
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        let format = |hex| {
            p.button(if hex { "hex" } else { "text" })
                .px(px(7.))
                .h(px(32.))
                .rounded_none()
                .child(if hex { "十六进制" } else { "文本" })
                .when(d.hex == hex, |b| {
                    b.text_color(p.accent).border_b_2().border_color(p.accent)
                })
                .on_click(cx.listener(move |s, _, w, cx| {
                    let d = &mut s.tab_mut().cells;
                    d.hex = hex;
                    d.buffer = None;
                    s.sync_cell(w, cx);
                    cx.notify();
                }))
        };
        let head = row()
            .h(px(36.))
            .px(px(6.))
            .gap(px(3.))
            .border_b_1()
            .border_color(p.border)
            .when(!d.editing, |r| r.child(format(false)).child(format(true)))
            .when(d.editing, |r| {
                r.child(bold("编辑副本").text_color(p.accent).px(px(7.)))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .border_l_1()
                    .border_color(p.border)
                    .px(px(9.))
                    .text_size(px(12.))
                    .child(format!(
                        "{}    {}    ·   {}",
                        key.field,
                        self.field_type(&key.field),
                        key.id
                    )),
            )
            .when(!d.hex && !inline, |r| {
                r.child(
                    p.button("cell-wrap")
                        .px(px(5.))
                        .aria_label("自动换行")
                        .text_color(if d.wrap { p.accent } else { p.muted })
                        .child(if d.wrap { I::Check } else { I::Square })
                        .when(!compact, |b| b.child("自动换行"))
                        .on_click(cx.listener(|s, _, w, cx| {
                            let d = &mut s.tab_mut().cells;
                            d.wrap = !d.wrap;
                            if let Some(Buffer::Text(v)) = &d.buffer {
                                v.update(cx, |e, cx| e.set_soft_wrap(d.wrap, w, cx));
                            }
                            cx.notify();
                        })),
                )
            })
            .child(
                p.button("copy-cell")
                    .aria_label("复制单元格内容")
                    .px(px(6.))
                    .child(I::Copy)
                    .when(!compact, |b| b.child("复制"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        if let Some(buf) = &s.tab().cells.buffer {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                buf.value(cx).to_string(),
                            ));
                            s.shelf.note = "已复制当前显示的内容".into();
                            cx.notify();
                        }
                    })),
            )
            .when(!d.editing && self.editable(), |r| {
                r.child(
                    p.button("edit-cell")
                        .text_color(p.accent)
                        .child(if saved {
                            "编辑草稿"
                        } else {
                            "编辑副本"
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.edit_cell(w, cx))),
                )
            })
            .child(
                p.button("close-cell")
                    .aria_label("收起单元格编辑器")
                    .px(px(6.))
                    .child(I::Close)
                    .on_click(cx.listener(|s, _, w, cx| s.show_cell(false, w, cx))),
            );
        let bar = row()
            .h(px(32.))
            .gap(px(6.))
            .px(px(12.))
            .text_size(px(12.))
            .text_color(p.muted);
        let footer = if let Some(ask) = d.ask {
            bar.child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_color(p.danger)
                    .child(if ask == Ask::Discard {
                        "放弃未保存的修改？"
                    } else {
                        "删除这份本地草稿？"
                    }),
            )
            .child(
                p.button("cell-keep")
                    .child(if ask == Ask::Discard {
                        "继续编辑"
                    } else {
                        "取消"
                    })
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.tab_mut().cells.ask = None;
                        cx.notify();
                    })),
            )
            .child(
                p.button("cell-discard")
                    .text_color(p.danger)
                    .child(if ask == Ask::Discard {
                        "放弃修改"
                    } else {
                        "删除"
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.finish_cell(false, w, cx))),
            )
        } else if d.editing {
            bar.child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .when(!d.message.is_empty(), |t| t.text_color(p.danger))
                    .child(if d.message.is_empty() {
                        "仅保留在当前标签页".into()
                    } else {
                        d.message.clone()
                    }),
            )
            .child(
                p.button("cancel-cell")
                    .child("取消")
                    .on_click(cx.listener(|s, _, w, cx| s.finish_cell(false, w, cx))),
            )
            .child(
                p.primary_button("save-cell")
                    .h(px(26.))
                    .child("保存草稿")
                    .when(!changed || !d.message.is_empty(), |b| b.opacity(0.45))
                    .on_click(cx.listener(|s, _, w, cx| s.finish_cell(true, w, cx))),
            )
        } else {
            let original = self.cell_original();
            let text = if !d.original {
                d.drafts.get(key).unwrap_or(&original)
            } else {
                &original
            };
            let info = if self.cell_source().is_none() {
                "缺失".into()
            } else if self.cell_source().is_some_and(Value::is_null) && (d.original || !saved) {
                "空值 (null)".into()
            } else if d.hex {
                format!("{} 字节", text.len())
            } else {
                format!("{} 个字符", text.chars().count())
            };
            bar.child(info).child(spacer()).when(saved, |b| {
                b.children([true, false].into_iter().map(|original| {
                    p.button(if original {
                        "see-original"
                    } else {
                        "see-draft"
                    })
                    .child(if original { "原值" } else { "本地草稿" })
                    .when(d.original == original, |b| {
                        b.text_color(p.accent).bg(p.soft)
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let d = &mut s.tab_mut().cells;
                        d.original = original;
                        d.buffer = None;
                        s.sync_cell(w, cx);
                        cx.notify();
                    }))
                }))
                .child(
                    p.button("delete-draft")
                        .text_color(p.danger)
                        .child("删除草稿")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.tab_mut().cells.ask = Some(Ask::Delete);
                            cx.notify();
                        })),
                )
            })
        };
        column()
            .flex_none()
            .h(px(d.height))
            .max_h(relative(0.62))
            .bg(p.raised)
            .child(grip)
            .child(head)
            .when(d.editing || saved && !d.original, |b| {
                b.child(
                    div()
                        .px(px(12.))
                        .py(px(3.))
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .truncate()
                        .child(format!(
                            "本次查询原值    {}",
                            self.cell_source().map_or_else(
                                || "缺失".into(),
                                |v| if let Some(t) = v.as_str() {
                                    t.chars().take(180).collect()
                                } else {
                                    v.to_string()
                                }
                            )
                        )),
                )
            })
            .child(self.buffer_view(buffer, p, kind, cx))
            .child(footer)
    }
}
