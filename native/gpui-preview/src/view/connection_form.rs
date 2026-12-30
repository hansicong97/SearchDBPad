use super::*;

impl Workbench {
    fn stored_secret(&self, cx: &App) -> bool {
        self.owner(cx)
            .and_then(|id| self.shelf.store.read().profile(id).ok())
            .is_some_and(|p| p.remembered())
    }

    fn save_form(&mut self, connect: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect(w, cx) || !self.check_address(w, cx) {
            return;
        }
        let ws = self.active();
        let mut address = ws.endpoint(cx);
        address.folder = ws.form_folder.clone();
        let remember = ws.basic && ws.remember_password;
        let stored = self.stored_secret(cx);
        let supplied = !ws.password.read(cx).value().is_empty();
        if remember && !stored && !supplied {
            self.active_mut().error = "请填写密码，或取消勾选「记住密码」。".into();
            self.active().password.update(cx, |e, cx| e.focus(w, cx));
            cx.notify();
            return;
        }
        match self.save_profile(
            &address.name,
            address.folder.clone(),
            // Explicit offline saves have no handshake. For "保存并连接",
            // store metadata now and remember only the authenticated value.
            !connect && remember && supplied,
            stored && !remember,
            cx,
        ) {
            Ok(None) => {
                self.active_mut().error.clear();
                self.shelf.note = "连接已保存".into();
                if connect {
                    self.active_mut().form_mode = FormMode::Retry;
                    self.connect(w, cx);
                } else {
                    if self.active().endpoint_at_connect.is_some() {
                        self.active_mut().endpoint_at_connect = Some(address);
                    }
                    self.go_home(w, cx);
                }
            }
            Ok(Some((_new, previous))) => {
                // Different servers/accounts must never inherit a session or its drafts.
                self.active_mut().load_address(&previous, w, cx);
                self.shelf.note = "已另存为新连接，原连接的凭据和草稿未转移。".into();
                self.go_home(w, cx);
            }
            Err(err) => self.active_mut().error = err.message().to_owned(),
        }
        cx.notify()
    }

    pub(super) fn unlock_profile(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect(w, cx) || self.active().form_mode != FormMode::Password {
            return;
        }
        if self.active().password.read(cx).value().is_empty() {
            self.active_mut().error = "请填写密码。".into();
            self.active().password.update(cx, |e, cx| e.focus(w, cx));
            cx.notify();
        } else {
            self.active_mut().form_mode = FormMode::Opening;
            self.connect(w, cx);
        }
    }

    fn remember_box(&self, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        p.button("remember-secret")
            .px_0()
            .child(if self.active().remember_password {
                I::Check
            } else {
                I::Square
            })
            .child("记住密码")
            .on_click(cx.listener(|s, _, w, cx| {
                if s.can_connect(w, cx) {
                    s.active_mut().remember_password = !s.active().remember_password;
                    cx.notify();
                }
            }))
    }

    pub(super) fn unlock_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let ws = self.active();
        let opening = ws.handshake.is_some();
        let address = ws.endpoint(cx);
        column()
            .p(px(20.))
            .gap(px(12.))
            .child(
                row()
                    .gap(px(8.))
                    .child(engine(ws.engine))
                    .child(bold(address.name).truncate()),
            )
            .child(div().truncate().text_color(p.muted).child(address.url))
            .when(!opening, |b| {
                b.child(
                    row()
                        .gap(px(8.))
                        .child("账号")
                        .child(div().truncate().child(address.username)),
                )
                .child(Input::new(&ws.password).aria_label("密码"))
                .when(!ws.error.is_empty(), |d| {
                    d.child(div().text_color(p.danger).child(ws.error.clone()))
                })
            })
            .child(
                row()
                    .gap(px(8.))
                    .when(!opening, |d| d.child(self.remember_box(p, cx)))
                    .child(spacer())
                    .when(!opening, |d| {
                        d.child(
                            p.button("dismiss-login")
                                .child("取消")
                                .on_click(cx.listener(|s, _, w, cx| s.go_home(w, cx))),
                        )
                    })
                    .child(
                        p.primary_button("unlock")
                            .child(if opening { "停止" } else { "连接" })
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if opening {
                                    s.stop_handshake(cx)
                                } else {
                                    s.unlock_profile(w, cx)
                                }
                            })),
                    ),
            )
    }

    pub(super) fn address_fields(&self, p: Palette, cx: &Context<Self>) -> Div {
        let ws = self.active();
        let locked = ws.handshake.is_some();
        let field = |input: &Entity<InputState>, name: &'static str, host| {
            let weak = cx.weak_entity();
            Input::new(input)
                .disabled(locked)
                .aria_label(name)
                .on_paste(move |item, w, cx| {
                    let Some(text) = item.text() else {
                        return false;
                    };
                    weak.update(cx, |s, cx| {
                        let handled = s.active_mut().pasted_address(&text, host, w, cx);
                        if handled {
                            cx.notify();
                        }
                        handled
                    })
                    .unwrap_or(false)
                })
        };
        let protocol = Trigger::default();
        column()
            .flex_none()
            .gap(px(6.))
            .child(
                row()
                    .text_color(p.muted)
                    .child("服务地址")
                    .child(spacer())
                    .child(
                        p.button("path-toggle")
                            .text_color(p.accent)
                            .h(px(22.))
                            .px(px(3.))
                            .child(if !ws.path_visible {
                                "＋ 路径"
                            } else if ws.path.read(cx).value().is_empty() {
                                "收起路径"
                            } else {
                                "服务路径"
                            })
                            .on_click(cx.listener(|s, _, w, cx| {
                                if !s.can_connect(w, cx) {
                                    return;
                                }
                                let ws = s.active_mut();
                                ws.path_visible =
                                    !ws.path_visible || !ws.path.read(cx).value().is_empty();
                                if ws.path_visible {
                                    ws.path.update(cx, |e, cx| e.focus(w, cx));
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        p.button("protocol")
                            .relative()
                            .w(px(92.))
                            .h(px(32.))
                            .border_1()
                            .border_color(p.border)
                            .aria_label("协议")
                            .child(protocol.track())
                            .child(if ws.https { "https://" } else { "http://" })
                            .child(spacer())
                            .child(I::ChevronDown)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if !s.can_connect(w, cx) {
                                    return;
                                }
                                let choices = [false, true]
                                    .into_iter()
                                    .map(|https| {
                                        Choice::new(
                                            if https { "https://" } else { "http://" },
                                            move |s, w, cx| {
                                                if s.active().https != https {
                                                    let ws = s.active_mut();
                                                    ws.https = https;
                                                    ws.authority = None;
                                                    ws.error.clear();
                                                    ws.clear_password(w, cx);
                                                }
                                                s.active().url.update(cx, |e, cx| e.focus(w, cx));
                                            },
                                        )
                                        .checked(s.active().https == https)
                                    })
                                    .collect();
                                s.choices(protocol.bounds(), 108., choices, cx);
                            })),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(field(&ws.url, "IP 地址或域名", true)),
                    )
                    .child(bold(":").text_color(p.muted))
                    .child(div().w(px(104.)).child(field(&ws.port, "端口号", false))),
            )
            .when(ws.path_visible, |b| {
                b.child(field(&ws.path, "服务路径", false))
            })
    }

    pub(super) fn basic_fields(&self, p: Palette, cx: &Context<Self>) -> Div {
        let ws = self.active();
        column()
            .flex_none()
            .gap(px(8.))
            .child(
                row()
                    .gap(px(10.))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&ws.user)
                                .aria_label("用户名")
                                .disabled(ws.handshake.is_some()),
                        ),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&ws.password)
                                .aria_label("密码")
                                .disabled(ws.handshake.is_some()),
                        ),
                    ),
            )
            .child(self.remember_box(p, cx))
    }

    pub(super) fn connection_actions(&self, p: Palette, cx: &Context<Self>) -> Div {
        if self.shelf.reconnect.is_some() {
            return row()
                .gap(px(8.))
                .pt(px(13.))
                .border_t_1()
                .border_color(p.border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .text_color(p.danger)
                        .child("重连会丢弃此连接所有标签的未应用筛选、单元格草稿和未保存编辑。"),
                )
                .child(
                    p.button("keep-cells")
                        .track_focus(&self.keep_focus)
                        .child("取消并保留")
                        .on_click(cx.listener(|s, _, w, cx| s.go_home(w, cx))),
                )
                .child(
                    p.button("discard-cells-reconnect")
                        .text_color(p.danger)
                        .child("丢弃并重连")
                        .on_click(cx.listener(|s, _, w, cx| s.confirm_reconnect(w, cx))),
                );
        }
        let ws = self.active();
        let new = !ws.engine_bound();
        let editing = ws.form_mode == FormMode::Settings && ws.profile.is_some();
        let changed = self.changed_address(cx).is_some();
        let busy = ws.handshake.is_some();
        let trigger = Trigger::default();
        let split = new && !busy;
        let save = editing || changed && ws.profile.is_some();
        column()
            .flex_none()
            .gap(px(8.))
            .when(save && changed, |d| {
                d.child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child("地址或账号已变更，请填写新名称另存。原连接的凭据和草稿保持独立。"),
                )
            })
            .child(
                row()
                    .gap(px(8.))
                    .pt(px(13.))
                    .border_t_1()
                    .border_color(p.border)
                    .when(!busy, |b| {
                        b.child(
                            p.button("test-connection")
                                .border_1()
                                .border_color(p.border)
                                .child("测试连接")
                                .on_click(cx.listener(|s, _, w, cx| s.try_connection(w, cx))),
                        )
                    })
                    .child(spacer())
                    .when(!busy, |b| {
                        b.child(
                            p.button("back")
                                .child("取消")
                                .on_click(cx.listener(|s, _, w, cx| s.go_home(w, cx))),
                        )
                    })
                    .when(split, |b| {
                        b.child(
                            p.button("temporary")
                                .child("临时连接")
                                .on_click(cx.listener(|s, _, w, cx| s.connect(w, cx))),
                        )
                    })
                    .child(
                        row()
                            .relative()
                            .rounded(px(5.))
                            .overflow_hidden()
                            .bg(rgb(0x285dda))
                            .text_color(rgb(0xffffff))
                            .child(trigger.track())
                            .child(
                                p.primary_button("connect")
                                    .rounded_none()
                                    .px(px(13.))
                                    .h(px(32.))
                                    .child(if busy {
                                        "停止"
                                    } else if new {
                                        "保存并连接"
                                    } else if save && changed {
                                        "另存为新连接"
                                    } else if save {
                                        "保存"
                                    } else {
                                        "连接"
                                    })
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if busy {
                                            s.stop_handshake(cx)
                                        } else if new || save {
                                            s.save_form(new, w, cx)
                                        } else {
                                            s.connect(w, cx)
                                        }
                                    })),
                            )
                            .when(split, |b| {
                                b.child(
                                    p.primary_button("more-save")
                                        .aria_label("其他保存方式")
                                        .border_l_1()
                                        .border_color(rgba(0xffffff55))
                                        .h(px(32.))
                                        .px(px(7.))
                                        .rounded_none()
                                        .child(I::ChevronDown)
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            let target = trigger.bounds();
                                            s.choices(
                                                target,
                                                target.size.width.into(),
                                                vec![Choice::new("仅保存", |s, w, cx| {
                                                    s.save_form(false, w, cx)
                                                })],
                                                cx,
                                            );
                                        })),
                                )
                            }),
                    ),
            )
    }
}
