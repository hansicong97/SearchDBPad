//! The source strip always describes the submitted request. An unsent form
//! is visible only in the expanded filter editor.
use super::*;

impl QueryTab {
    pub(super) fn stopping(&self) -> bool {
        self.pending.as_ref().is_some_and(|a| a.stopped)
    }
    pub(super) fn waiting(&self) -> bool {
        self.browse.as_ref().is_some_and(|b| b.first_page.is_some())
    }
}

impl Workbench {
    pub(super) fn query_action(&self, width: f32, cx: &App) -> &'static str {
        let tab = self.tab();
        match &tab.state {
            Status::Running if tab.stopping() => "正在停止…",
            Status::Running => "停止",
            Status::Cancelled => "重新查询",
            Status::Error(_) if tab.blocked() => "刷新",
            Status::Error(_)
                if width >= 700.
                    && tab
                        .browse
                        .as_ref()
                        .is_some_and(|b| b.visible && b.dirty(tab, cx)) =>
            {
                "重试本次查询"
            }
            Status::Error(_) | Status::Partial => "重试",
            _ => "刷新",
        }
    }

    pub(super) fn source_bar(&self, p: Palette, width: f32, cx: &Context<Self>) -> Option<Div> {
        let tab = self.tab();
        let b = tab.browse.as_ref()?;
        // Reserve the final strip height while the first read is queued so
        // a background completion cannot move the user's active form.
        if tab.waiting() {
            return Some(
                row()
                    .h(px(33.))
                    .px(px(10.))
                    .bg(p.surface)
                    .border_b_1()
                    .border_color(p.border)
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child("等待同一连接空闲，修改不会排队。"),
            );
        }
        b.submitted.as_ref()?;
        let solr = self.active().engine == 2;
        let label = match &tab.state {
            Status::Running if tab.stopping() => "正在停止…",
            Status::Running => "正在查询",
            Status::Success => "当前结果",
            Status::Partial => "本次返回",
            _ => "本次查询",
        };
        let page = b.offset / b.page.max(1) + 1;
        let summary = b.applied.summary(solr);
        let reset = b.applied.count(solr) > 0 || !b.applied.order.key.is_empty();
        let other = self.running().is_some_and(|id| id != tab.id);
        let mut detail = format!("{summary}  ·  第 {page} 页  ·  每页 {} 条", b.page);
        if let Some(n) = b.min_exact_count {
            detail.push_str(&format!("  ·  minExactCount = {n}"));
        }
        Some(
            row()
                .h(px(33.))
                .px(px(10.))
                .gap(px(9.))
                .bg(p.surface)
                .border_b_1()
                .border_color(p.border)
                .text_size(px(12.))
                .text_color(p.muted)
                .child(bold(label).text_color(if tab.state == Status::Partial {
                    p.danger
                } else {
                    p.accent
                }))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .id("request-summary")
                        .tooltip(full_name(detail.clone()))
                        .aria_label(detail)
                        .child(summary)
                        .text_color(p.ink),
                )
                .child(format!("第 {page} 页"))
                .when(other, |d| {
                    d.child(div().text_color(p.muted).child(if width < 700. {
                        "另一标签查询中"
                    } else {
                        "另一标签正在查询，修改不会排队。"
                    }))
                })
                .when(reset, |d| {
                    d.child(
                        p.button("clear-current")
                            .text_color(p.accent)
                            .aria_label("清除筛选和排序")
                            .child(if width < 420. {
                                "清除"
                            } else {
                                "清除筛选和排序"
                            })
                            .when(!self.can_run(), |b| b.opacity(0.45).cursor_default())
                            .on_click(cx.listener(|s, _, w, cx| s.clear_filters(false, w, cx))),
                    )
                }),
        )
    }

    pub(super) fn query_feedback(&self, p: Palette, width: f32, cx: &Context<Self>) -> Div {
        let tab = self.tab();
        let b = tab.browse.as_ref();
        let failure = matches!(tab.state, Status::Error(_) | Status::Cancelled);
        let previous = b.and_then(|b| b.previous(&self.active().connection, &tab.target));
        let blocked = tab.blocked();
        let msg = match &tab.state {
            Status::Running if tab.stopping() => "正在停止…",
            Status::Running => "正在查询…",
            Status::Error(v) => v,
            Status::Cancelled => "已停止等待。服务器可能仍在处理这次查询。",
            _ if tab.waiting() => "空闲后只读取首页，不会应用正在编辑的筛选。",
            _ if self.confirm == Some(Close::Connection) => "关闭此连接会丢弃全部查询，按 Esc 保留",
            _ if self.confirm.is_some() => "请确认是否继续，按 Esc 保留",
            _ if self.running().is_some() => "另一标签正在查询，修改不会排队。",
            _ if self.active().form => "连接搜索引擎后，在左侧选择查询目标",
            _ if tab.target.is_empty() => "在左侧选择查询目标",
            _ if b.is_some() => "请重新打开数据集或应用筛选。",
            _ => "按 Ctrl+Enter 运行查询",
        };
        let no_data = failure && !blocked && b.is_some_and(|b| b.last.is_none());
        let adjust_count = tab.failure.is_some_and(|f| {
            matches!(
                f.code,
                "invalid_request" | "unsupported_capability" | "http_error"
            )
        }) && b.is_some_and(|b| b.min_exact_count.is_some());
        let mut info = column()
            .flex_none()
            .w_full()
            .min_h_full()
            .justify_center()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(7.))
            .text_color(p.muted)
            .when(!failure, |d| {
                d.child(div().text_size(px(23.)).child(I::SquareTerminal))
            })
            .child(
                bold(msg.to_owned()).text_color(if matches!(tab.state, Status::Error(_)) {
                    p.danger
                } else {
                    p.ink
                }),
            )
            .when(no_data, |d| d.child("还没有取得记录。"))
            .when(adjust_count, |d| {
                d.child("若服务不接受计数偏好，请在设置中选择「跟随服务端」后新开浏览标签。")
            });
        if failure {
            let actions = row()
                .flex_wrap()
                .justify_center()
                .gap(px(7.))
                .when(!blocked, |r| {
                    r.child(
                        p.button("correct-query")
                            .text_color(p.accent)
                            .child(if b.is_some() {
                                "修改筛选"
                            } else {
                                "修改查询"
                            })
                            .on_click(cx.listener(|s, _, w, cx| s.edit_conditions(w, cx))),
                    )
                })
                .when(blocked, |r| {
                    let missing = tab.failure.is_some_and(|f| f.code == "resource_not_found");
                    r.child(
                        p.primary_button("repair-connection")
                            .child(if missing {
                                "刷新目录"
                            } else {
                                "重新连接"
                            })
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if missing {
                                    s.refresh_catalog(w, cx);
                                } else {
                                    s.connection_dialog(FormMode::Retry, w, cx);
                                }
                            })),
                    )
                })
                .when_some(tab.failure.filter(|f| f.code != "cancelled"), |r, f| {
                    r.child(
                        p.button("show-code")
                            .child(if tab.show_error_code {
                                f.code
                            } else {
                                "查看错误码"
                            })
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.tab_mut().show_error_code = !s.tab().show_error_code;
                                cx.notify();
                            })),
                    )
                });
            info = info.child(actions);
            if let Some(last) = previous {
                info = info.child(
                    column()
                        .flex_none()
                        .items_center()
                        .gap(px(3.))
                        .max_w(px((width - 32.).max(232.)))
                        .child(
                            div()
                                .text_color(p.ink)
                                .text_size(px(12.))
                                .child(format!("上次成功    {}", last.label)),
                        )
                        .child(
                            row()
                                .gap(px(4.))
                                .flex_wrap()
                                .justify_center()
                                .child(
                                    p.button("restore-success")
                                        .text_color(p.accent)
                                        .child("按上次成功条件重查")
                                        .when(!self.can_run(), |b| b.opacity(0.5).cursor_default())
                                        .on_click(
                                            cx.listener(|s, _, w, cx| s.restore_success(w, cx)),
                                        ),
                                )
                                .child(
                                    div().text_size(px(12.)).child("将重新读取，数据可能变化。"),
                                ),
                        ),
                );
            }
        }
        div().size_full().child(
            div()
                .id(("response-state", tab.id))
                .size_full()
                .overflow_y_scroll()
                .child(info),
        )
    }
}
