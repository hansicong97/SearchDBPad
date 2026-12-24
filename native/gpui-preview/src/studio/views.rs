use super::*;
mod analysis;
mod overview;
mod preferences;
mod records;
mod tasks;
mod templates;
use gpui_component::{
    Icon,
    input::{Editor, Input},
};
use gpui_kit_assets::IconName as I;

impl Page {
    fn icon(self) -> I {
        match self {
            Library => I::FolderOpen,
            Records => I::BookOpen,
            Builder => I::Settings2,
            Compare => I::Replace,
            Resources => I::HardDrive,
            Documents => I::FileText,
            Indices => I::LayoutDashboard,
            Names => I::Star,
            Tasks => I::Cpu,
            Transfer => I::ArrowDown,
            Backup => I::RefreshCw,
            Columns => I::PanelLeft,
            Parameters => I::FileText,
            Preferences => I::Settings2,
        }
    }
}

fn line() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .flex_none()
        .min_w_0()
}
fn stack() -> Div {
    div().flex().flex_col().flex_none().min_w_0().gap(px(12.))
}
fn wrap() -> Div {
    line().flex_wrap()
}
fn heading(t: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(t.into())
}
fn muted(t: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .text_color(p.muted)
        .text_size(px(12.))
        .line_height(px(20.))
        .child(t.into())
}
fn spread() -> Div {
    div().flex_1().min_w_0()
}
fn item(label: impl Into<SharedString>, text: impl Into<SharedString>, p: Palette) -> Div {
    stack()
        .gap(px(1.))
        .flex_1()
        .min_w_0()
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(label.into()),
        )
        .child(muted(text, p).truncate())
}
fn card(p: Palette) -> Div {
    stack()
        .border_1()
        .rounded(px(8.))
        .border_color(p.border)
        .bg(p.raised)
        .p(px(16.))
}
fn field(title: impl Into<SharedString>, state: &Entity<InputState>, p: Palette) -> Div {
    stack()
        .gap(px(5.))
        .min_w(px(136.))
        .flex_1()
        .child(muted(title, p))
        .child(Input::new(state))
}
fn action(id: impl Into<ElementId>, title: impl Into<SharedString>, p: Palette) -> Stateful<Div> {
    let id = id.into();
    let node = line().id(id.clone());
    #[cfg(feature = "probe")]
    let node = driver::mark(node, &id);
    node.justify_center()
        .px(px(11.))
        .h(px(31.))
        .rounded(px(5.))
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .text_color(p.ink)
        .cursor_pointer()
        .whitespace_nowrap()
        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
        .hover(move |e| e.bg(p.soft).border_color(p.accent).text_color(p.accent))
        .child(title.into())
}
fn primary(id: impl Into<ElementId>, t: impl Into<SharedString>, p: Palette) -> Stateful<Div> {
    action(id, t, p)
        .bg(rgb(0x285dda))
        .text_color(rgb(0xffffff))
        .border_color(rgb(0x285dda))
        .hover(|s| s.bg(rgb(0x2658c5)).text_color(rgb(0xffffff)))
}
fn option(
    id: impl Into<ElementId>,
    t: impl Into<SharedString>,
    selected: bool,
    p: Palette,
) -> Stateful<Div> {
    action(id, t, p).when(selected, |b| {
        b.text_color(p.accent)
            .bg(p.soft)
            .border_color(p.accent)
            .font_weight(FontWeight::SEMIBOLD)
    })
}
fn edit(editor: &Entity<EditorState>, height: f32, p: Palette) -> Div {
    div()
        .h(px(height))
        .flex_none()
        .bg(p.raised)
        .border_1()
        .border_color(p.border)
        .rounded(px(6.))
        .overflow_hidden()
        .child(
            Editor::new(editor)
                .h(relative(1.))
                .bordered(false)
                .appearance(false),
        )
}
impl Workbench {
    pub(crate) fn panel_view(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let ui = self.panel();
        let small = w.viewport_size().width < px(850.);
        let height = f32::from(w.viewport_size().height);
        let locked = ui.busy() || ui.prompt.is_some();
        let status = if self.active().writes_enabled() {
            "允许写入"
        } else {
            "只读"
        };
        let title = ui.page.title();
        let scope = if self.active().live() {
            let target = if ui.page == Transfer {
                val(&ui.target, cx)
            } else {
                self.tab().target.clone()
            };
            format!("{}   /   {}", self.address_label(), target)
        } else {
            self.active().title(cx)
        };
        let top = line()
            .h(px(56.))
            .px(px(17.))
            .bg(p.raised)
            .border_b_1()
            .border_color(p.border)
            .child(
                action(
                    "studio-back",
                    if ui.can_background() {
                        "转到后台"
                    } else if ui.prompt.is_some() {
                        "取消  Esc"
                    } else {
                        "返回工作台  Esc"
                    },
                    p,
                )
                .when(ui.busy() && !ui.can_background(), |b| b.opacity(0.5))
                .on_click(cx.listener(|s, _, w, cx| s.close_panel(w, cx))),
            )
            .child(
                div()
                    .ml(px(12.))
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .ml(px(10.))
                    .text_color(p.muted)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(scope),
            )
            .when(self.active().live(), |b| {
                b.child(
                    action("studio-access", status, p)
                        .text_color(if self.active().writes_enabled() {
                            p.danger
                        } else {
                            p.accent
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.access(w, cx))),
                )
            });
        let mut menu = stack().gap(px(4.)).p(px(10.));
        for (group, pages) in [
            (
                "工作台",
                &[Library, Builder, Records, Parameters, Compare, Columns][..],
            ),
            (
                "当前连接",
                &[Resources, Documents, Indices, Names, Tasks, Transfer][..],
            ),
            ("本地", &[Preferences, Backup][..]),
        ] {
            if !pages.iter().any(|v| v.available(self.active())) {
                continue;
            }
            menu = menu.child(muted(group, p).mt(px(9.)).ml(px(10.)).mb(px(3.)));
            for &page in pages {
                if !page.available(self.active()) {
                    continue;
                }
                let active = ui.page == page;
                let id = ElementId::from(("studio-nav", page as usize));
                let nav = line().id(id.clone());
                #[cfg(feature = "probe")]
                let nav = driver::mark(nav, &id);
                menu = menu.child(
                    nav.h(px(36.))
                        .rounded(px(6.))
                        .px(px(10.))
                        .text_color(if active { p.accent } else { p.ink })
                        .when(active, |m| m.bg(p.soft).font_weight(FontWeight::SEMIBOLD))
                        .child(Icon::new(page.icon()))
                        .child(page.title())
                        .when(!locked, |m| {
                            m.cursor_pointer()
                                .hover(move |b| b.bg(p.soft))
                                .on_click(cx.listener(move |s, _, w, cx| s.open_panel(page, w, cx)))
                        }),
                );
            }
        }
        if !self.active().live() {
            menu = menu.child(muted("连接后可管理资源、文档和传输任务。", p).m(px(10.)));
        }
        let content = if let Some(prompt) = &ui.prompt {
            self.confirmation(prompt, p, cx)
        } else if let Some(task) = &ui.task {
            self.progress(task, p, cx)
        } else if ui.processing_backup {
            card(p).child(heading("正在处理本机配置副本…"))
        } else if ui.pending_file {
            card(p).child(heading("请在系统对话框中选择文件"))
        } else {
            match ui.page {
                Library => self.library_page(p, cx),
                Records => self.record_page(p, cx),
                Builder => self.builder_page(p, cx),
                Compare => self.compare_page(p, cx),
                Columns => self.column_page(p, cx),
                Parameters => self.parameters_page(p, cx),
                Transfer => self.transfer_page(p, cx),
                Backup => self.backup_page(p, cx),
                Preferences => self.preferences_page(p, cx),
                _ => self.management_page(p, cx),
            }
        };
        let mut body = stack()
            .mx_auto()
            .w_full()
            .max_w(px(1250.))
            .p(px(if small { 13. } else { 24. }))
            .gap(px(15.))
            .child(content);
        if let Some(doc) = &ui.result {
            body = body.child(
                stack()
                    .gap(px(0.))
                    .border_1()
                    .border_color(p.border)
                    .rounded(px(7.))
                    .overflow_hidden()
                    .child(
                        line()
                            .h(px(34.))
                            .bg(p.sidebar)
                            .px(px(12.))
                            .child(heading(if ui.prompt.is_some() {
                                "待执行内容"
                            } else {
                                "详情"
                            }))
                            .child(spread())
                            .child(doc.copy_button(p))
                            .when(ui.prompt.is_none(), |b| {
                                b.child(
                                    action("studio-hide-result", "收起", p).h(px(24.)).on_click(
                                        cx.listener(|s, _, _, cx| {
                                            s.panel_mut().result = None;
                                            cx.notify();
                                        }),
                                    ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .h(px((height - 355.).clamp(210., 600.)))
                            .child(doc.render(p)),
                    ),
            );
        }
        let status = if ui.error || !ui.status.is_empty() {
            ui.status.clone()
        } else if !self.shelf.warning.is_empty() {
            self.shelf.warning.clone()
        } else if self.active().writes_enabled() {
            "临时写权限生效 · 切换连接后自动恢复只读".into()
        } else {
            "写操作默认关闭   ·   Esc 返回工作台".into()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.surface)
            .text_color(p.ink)
            .track_focus(&ui.focus)
            .font_family("Microsoft YaHei UI")
            .text_size(px(13.))
            .child(top)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("studio-menu")
                            .w(px(if small { 131. } else { 178. }))
                            .h_full()
                            .flex_none()
                            .overflow_y_scroll()
                            .border_r_1()
                            .border_color(p.border)
                            .bg(p.sidebar)
                            .child(menu),
                    )
                    .child(
                        div()
                            .id((
                                "studio-scroll",
                                ui.id as usize * 8
                                    + usize::from(ui.prompt.is_some())
                                    + 2 * usize::from(ui.busy()),
                            ))
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .child(body),
                    ),
            )
            .child(
                div()
                    .px(px(18.))
                    .py(px(9.))
                    .bg(p.raised)
                    .border_t_1()
                    .flex_none()
                    .border_color(p.border)
                    .text_color(if ui.error { p.danger } else { p.accent })
                    .line_height(px(19.))
                    .child(status),
            )
    }

    fn confirmation(&self, q: &Prompt, p: Palette, cx: &mut Context<Self>) -> Div {
        let positive = matches!(
            q.confirm,
            Confirm::Copy | Confirm::Arm | Confirm::Resume { .. }
        );
        card(p)
            .gap(px(15.))
            .child(
                heading(q.title.clone())
                    .text_color(if positive { p.accent } else { p.danger })
                    .text_size(px(17.)),
            )
            .child(div().line_height(px(24.)).child(q.detail.clone()))
            .when(!q.expected.is_empty(), |b| {
                b.child(
                    line()
                        .child(muted("请输入", p))
                        .child(heading(q.expected.clone()).text_color(p.accent))
                        .child(muted("以确认", p)),
                )
                .child(Input::new(&self.panel().typed))
            })
            .child(
                line()
                    .child(
                        action("prompt-back", "取消", p)
                            .on_click(cx.listener(|s, _, w, cx| s.close_panel(w, cx))),
                    )
                    .child(
                        primary(
                            "prompt-submit",
                            if matches!(q.confirm, Confirm::Resume { .. }) {
                                "恢复并开启"
                            } else {
                                "确认执行"
                            },
                            p,
                        )
                        .when(!positive, |b| {
                            b.bg(rgb(0xb13f48))
                                .border_color(rgb(0xb13f48))
                                .hover(|e| e.bg(rgb(0x96343d)))
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.confirm_panel(w, cx))),
                    ),
            )
    }

    fn progress(&self, job: &Job, p: Palette, cx: &mut Context<Self>) -> Div {
        let stats = job.signal.progress();
        let title = match job.kind {
            JobKind::Read => "读取服务信息",
            JobKind::Write => "等待服务端响应",
            JobKind::Scan => "预览文件",
            JobKind::Import => "导入文档",
            JobKind::Export => "导出文档",
        };
        let percent = if stats.total == 0 {
            0.12
        } else {
            (stats.processed as f32 / stats.total as f32).clamp(0., 1.)
        };
        card(p)
            .child(heading(title))
            .child(muted(self.address_label(), p))
            .child(
                div().w_full().h(px(5.)).rounded_full().bg(p.sidebar).child(
                    div()
                        .w(relative(percent))
                        .h_full()
                        .bg(p.accent)
                        .rounded_full(),
                ),
            )
            .when(!matches!(job.kind, JobKind::Read | JobKind::Write), |b| {
                b.child(stats.description()).child(muted(
                    if job.kind == JobKind::Import {
                        "转到后台后可继续查询。导入期间请留在当前连接，底栏可查看进度或停止。"
                    } else {
                        "转到后台后可继续查询和切换连接。回到此连接可从底栏查看进度或停止。"
                    },
                    p,
                ))
            })
            .when(matches!(job.kind, JobKind::Import | JobKind::Write), |b| {
                b.child(muted(
                    "停止将中断客户端请求。已发送或已提交的写入可能生效，请核对服务端。",
                    p,
                ))
            })
            .child(
                line().child(
                    action(
                        "stop-panel-task",
                        if job.signal.cancelled() {
                            "停止中…"
                        } else {
                            "停止"
                        },
                        p,
                    )
                    .text_color(p.danger)
                    .on_click(cx.listener(|s, _, _, cx| s.cancel_panel_job(cx))),
                ),
            )
    }

    fn library_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let ui = self.panel();
        let db = self.shelf.store.read();
        let ws = self.active();
        let saved = self.owner(cx).and_then(|id| db.profile(id).ok());
        let separate = self.changed_address(cx).is_some();
        let filter = val(&ui.filter, cx).to_lowercase();
        let mut body = stack();
        if self.shelf.store.persistent() {
            let crumb = if ui.folder.is_some() {
                db.breadcrumb(ui.folder.as_deref())
            } else {
                "根目录".to_owned()
            };
            let can_remember = ws.basic && !ws.password.read(cx).value().is_empty();
            body = body.child(
                card(p)
                    .child(
                        line()
                            .child(heading(if separate {
                                "另存为新连接"
                            } else if saved.is_some() {
                                "更新当前连接"
                            } else {
                                "保存当前连接"
                            }))
                            .child(muted(
                                format!(
                                    "{}   ·   {}",
                                    TITLES[ws.engine],
                                    if ws.basic { "Basic" } else { "无认证" }
                                ),
                                p,
                            )),
                    )
                    .child(div().truncate().child(ws.url.read(cx).value()))
                    .child(
                        wrap().child(field("名称", &ui.principal, p)).child(
                            spread()
                                .min_w(px(135.))
                                .child(muted("所选分组", p))
                                .child(div().h(px(32.)).pt(px(5.)).truncate().child(crumb)),
                        ),
                    )
                    .when(can_remember, |b| {
                        b.child(
                            line().child(
                                option(
                                    "remember",
                                    "使用 Windows 账户保护并记住密码",
                                    ui.remember,
                                    p,
                                )
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        let p = s.panel_mut();
                                        p.remember = !p.remember;
                                        p.forget = false;
                                        cx.notify();
                                    },
                                )),
                            ),
                        )
                    })
                    .when(saved.is_some_and(|p| p.remembered()), |b| {
                        b.child(line().child(
                            option("forget", "保存时移除已记住的密码", ui.forget, p).on_click(
                                cx.listener(|s, _, _, cx| {
                                    let p = s.panel_mut();
                                    p.forget = !p.forget;
                                    p.remember = false;
                                    cx.notify();
                                }),
                            ),
                        ))
                    })
                    .child(
                        wrap()
                            .child(
                                primary(
                                    "save-server",
                                    if separate {
                                        "另存并打开"
                                    } else {
                                        "保存连接"
                                    },
                                    p,
                                )
                                .on_click(cx.listener(|s, _, w, cx| s.update_profile(w, cx))),
                            )
                            .child(action("open-form", "编辑连接设置", p).on_click(cx.listener(
                                |s, _, w, cx| {
                                    s.close_panel(w, cx);
                                    s.settings(w, cx);
                                },
                            )))
                            .child(muted(
                                if separate {
                                    "地址或用户名已更改。请填写新名称，原凭据、历史和草稿不会带入。"
                                } else if ws.basic && !can_remember {
                                    "在连接前输入密码，再选择是否记住。"
                                } else {
                                    "变更地址或用户名请另存新连接。"
                                },
                                p,
                            )),
                    ),
            );
        } else {
            body = body.child(muted(self.shelf.warning.clone(), p).text_color(p.danger));
        }
        let mut groups = card(p).child(heading("分组")).child(
            wrap()
                .child(
                    option("group-root", "根目录", ui.folder.is_none(), p).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.panel_mut().folder = None;
                            cx.notify();
                        },
                    )),
                )
                .children(db.folders.iter().enumerate().map(|(i, f)| {
                    let id = f.id.clone();
                    option(
                        ("group", i),
                        db.breadcrumb(Some(&id)),
                        ui.folder.as_ref() == Some(&id),
                        p,
                    )
                    .max_w(px(305.))
                    .overflow_hidden()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.panel_mut().folder = Some(id.clone());
                        cx.notify();
                    }))
                })),
        );
        groups = groups.child(
            wrap()
                .child(field(
                    if ui.editing.is_some() {
                        "分组名称（上方选择父级）"
                    } else {
                        "新分组名称（建在所选分组下）"
                    },
                    &ui.field,
                    p,
                ))
                .child(
                    action(
                        "group-save",
                        if ui.editing.is_some() {
                            "保存更改"
                        } else {
                            "新建分组"
                        },
                        p,
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.save_group(w, cx))),
                )
                .when(ui.editing.is_some(), |b| {
                    b.child(action("cancel-group", "取消编辑", p).on_click(cx.listener(
                        |s, _, w, cx| {
                            s.panel_mut().editing = None;
                            set(&s.panel().field, "", w, cx);
                            cx.notify();
                        },
                    )))
                })
                .when_some(
                    ui.folder.clone().filter(|_| ui.editing.is_none()),
                    |b, id| {
                        let edit_id = id.clone();
                        b.child(action("edit-group", "编辑分组", p).on_click(cx.listener(
                            move |s, _, w, cx| {
                                if let Ok(f) = s.shelf.store.read().folder(&edit_id).cloned() {
                                    s.panel_mut().editing = Some((f.id, String::new()));
                                    s.panel_mut().folder = f.parent;
                                    set(&s.panel().field, f.name, w, cx);
                                    cx.notify();
                                }
                            },
                        )))
                        .child(
                            action("delete-group", "删除", p)
                                .text_color(p.danger)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.erase(Erase::Folder(id.clone()), w, cx)
                                })),
                        )
                    },
                ),
        );
        let mut list = card(p).child(
            line()
                .child(heading(format!("已保存  {}", db.profiles.len())))
                .child(spread())
                .child(
                    div()
                        .w(px(225.))
                        .child(Input::new(&ui.filter).cleanable(true)),
                ),
        );
        let mut profiles = db
            .profiles
            .iter()
            .map(|x| (db.breadcrumb(x.address.folder.as_deref()), x))
            .collect::<Vec<_>>();
        profiles.sort_by(|(a, x), (b, y)| a.cmp(b).then(x.address.name.cmp(&y.address.name)));
        if profiles.is_empty() {
            list = list.child(muted("还没有本地连接。保存后可在这里打开。", p));
        }
        for (i, (group, profile)) in profiles.into_iter().enumerate() {
            let address = &profile.address;
            let label = format!(
                "{}{}{}",
                group,
                if group.is_empty() { "" } else { " / " },
                address.name
            );
            let meta = format!(
                "{}  ·  {}   {}",
                TITLES[address.engine],
                address.url,
                if profile.remembered() {
                    "密码已保护"
                } else if !address.username.is_empty() {
                    "需输入密码"
                } else {
                    ""
                }
            );
            if !format!("{label} {meta}").to_lowercase().contains(&filter) {
                continue;
            }
            let id = profile.id.clone();
            let del = id.clone();
            list = list.child(
                line()
                    .child(Icon::new(I::HardDrive))
                    .child(item(label, meta, p))
                    .child(action(("server-load", i), "打开", p).on_click(cx.listener(
                        move |s, _, w, cx| {
                            if let Err(e) = s.load_profile(&id, w, cx) {
                                s.panel_error(e.message(), cx)
                            }
                        },
                    )))
                    .child(
                        action(("server-delete", i), "移除", p)
                            .text_color(p.danger)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.erase(Erase::Profile(del.clone()), w, cx)
                            })),
                    ),
            );
        }
        body.child(list)
            .when(self.shelf.store.persistent(), |b| b.child(groups))
    }

    fn builder_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let ui = self.panel();
        let solr = self.active().engine == 2;
        let mut builder = card(p)
            .child(
                line()
                    .child(heading(if solr { "Solr 参数" } else { "简单查询" }))
                    .child(spread())
                    .child(
                        action("builder-reset", "从当前查询还原", p)
                            .on_click(cx.listener(|s, _, w, cx| s.reset_condition(w, cx))),
                    ),
            )
            .child(muted(
                "条件保留在当前标签中。生成的新查询使用下方参数，原查询保持不变。",
                p,
            ));
        if solr {
            builder = builder
                .child(field("q  ·  查询条件", &ui.principal, p))
                .child(muted("fq  ·  每行一个过滤条件，按原顺序传递", p))
                .child(edit(&ui.editor, 112., p))
                .child(
                    wrap()
                        .child(field("sort  ·  排序", &ui.aux, p))
                        .child(field("start  ·  偏移", &ui.field, p))
                        .child(field("rows  ·  每页条数", &ui.count, p)),
                );
        } else {
            if let Some(fields) = self.tab().schema["fields"]
                .as_array()
                .filter(|a| !a.is_empty())
            {
                let needle = val(&ui.filter, cx).to_lowercase();
                let names = fields
                    .iter()
                    .filter_map(|f| f["name"].as_str())
                    .filter(|name| needle.is_empty() || name.to_lowercase().contains(&needle))
                    .take(6)
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                builder = builder
                    .child(
                        line()
                            .child(muted("从 Mapping 选择", p))
                            .child(spread().max_w(px(292.)).child(Input::new(&ui.filter))),
                    )
                    .child(
                        wrap()
                            .when(names.is_empty(), |b| {
                                b.child(muted("没有匹配字段，仍可手动输入。", p))
                            })
                            .children(names.into_iter().enumerate().map(|(i, name)| {
                                option(
                                    ("builder-field", i),
                                    name.clone(),
                                    val(&ui.principal, cx) == name,
                                    p,
                                )
                                .max_w(px(220.))
                                .truncate()
                                .on_click(cx.listener(
                                    move |s, _, w, cx| {
                                        set(&s.panel().principal, &name, w, cx);
                                        if query::OPERATORS[s.panel().operator] != "exists" {
                                            s.panel().field.update(cx, |e, cx| e.focus(w, cx));
                                        }
                                    },
                                ))
                            })),
                    )
            }
            builder = builder
                .child(wrap().child(field("字段名", &ui.principal, p)).child(field(
                    "每页条数",
                    &ui.count,
                    p,
                )))
                .child(
                    wrap().children(query::OPERATORS.iter().enumerate().map(|(i, &name)| {
                        let name = format!(
                            "{} · {name}",
                            ["等于", "匹配", "大于", "不小于", "小于", "不大于", "存在"][i]
                        );
                        option(("operator", i), name, ui.operator == i, p).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.panel_mut().operator = i;
                                s.condition_edited(s.panel().id, cx);
                            },
                        ))
                    })),
                )
                .when(query::OPERATORS[ui.operator] != "exists", |b| {
                    b.child(field(
                        if ui.operator == 1 {
                            "匹配文本"
                        } else {
                            if ui.operator == 0 {
                                "值  ·  长编号保留为文本，双引号可指定文本"
                            } else {
                                "范围值  ·  超出安全精度时请核对数值或用双引号指定文本"
                            }
                        },
                        &ui.field,
                        p,
                    ))
                });
        }
        builder = builder.child(
            wrap()
                .child(
                    primary("build-preview", "预览查询", p)
                        .on_click(cx.listener(|s, _, w, cx| s.build_query(None, false, w, cx))),
                )
                .child(
                    action("build-apply", "在新标签打开", p)
                        .on_click(cx.listener(|s, _, w, cx| s.build_query(None, true, w, cx))),
                )
                .when(self.can_run(), |b| {
                    b.child(
                        primary("build-run", "新标签运行", p)
                            .on_click(cx.listener(|s, _, w, cx| s.run_condition(w, cx))),
                    )
                })
                .when(!solr, |b| {
                    b.child(action("sort-asc", "按字段升序", p).on_click(
                        cx.listener(|s, _, w, cx| s.build_query(Some(false), true, w, cx)),
                    ))
                    .child(action("sort-desc", "按字段降序", p).on_click(
                        cx.listener(|s, _, w, cx| s.build_query(Some(true), true, w, cx)),
                    ))
                }),
        );
        stack().child(builder).child(
            card(p).child(heading("当前标签")).child(
                wrap()
                    .child(
                        action("resize-page", "应用每页条数并重跑", p)
                            .on_click(cx.listener(|s, _, w, cx| s.resize_page(w, cx))),
                    )
                    .child(
                        action("go-records", "收藏、草稿与历史", p)
                            .on_click(cx.listener(|s, _, w, cx| s.open_panel(Records, w, cx))),
                    )
                    .child(
                        action("go-compare", "固定或比较结果", p)
                            .on_click(cx.listener(|s, _, w, cx| s.open_panel(Compare, w, cx))),
                    ),
            ),
        )
    }

    fn commit_line(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        wrap().child(muted("Solr 提交", p)).children(
            [Commit::Server, Commit::Soft, Commit::Hard]
                .into_iter()
                .enumerate()
                .map(|(i, policy)| {
                    option(
                        ("commit", i),
                        policy.label(),
                        self.panel().commit == policy,
                        p,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.panel_mut().commit = policy;
                        cx.notify();
                    }))
                }),
        )
    }

    fn management_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let panel = self.panel();
        let work = panel.work;
        let ws = self.active();
        let actions = wrap().children(
            panel
                .page
                .operations()
                .iter()
                .copied()
                .filter(|op| op.available(ws))
                .enumerate()
                .map(|(i, op)| {
                    option(("operation", i), op.label(), work == op, p)
                        .on_click(cx.listener(move |s, _, w, cx| s.choose_work(op, w, cx)))
                }),
        );
        let mut form = card(p).child(line().child(heading(work.label())).child(spread()).when(
            matches!(work, Work::Write(_)),
            |b| {
                b.child(muted(
                    if ws.writes_enabled() {
                        "每次提交需确认"
                    } else {
                        "当前只读，可先编辑请求"
                    },
                    p,
                ))
            },
        ));
        if work.needs_target() || work.name().is_some() {
            form = form.child(
                wrap()
                    .when(work.needs_target(), |b| {
                        b.child(field(
                            if ws.engine == 2 {
                                "目标资源"
                            } else {
                                "目标索引"
                            },
                            &panel.target,
                            p,
                        ))
                    })
                    .when_some(work.name(), |b, label| {
                        b.child(field(label, &panel.principal, p))
                    }),
            );
        }
        match work {
            Work::Read(_) => {
                form = form.child(
                    wrap()
                        .child(
                            primary("inspect", "读取最新信息", p)
                                .on_click(cx.listener(|s, _, w, cx| s.inspect(w, cx))),
                        )
                        .when(work == Work::Read(Inspect::Resources), |b| {
                            b.child(
                                action("resource-refresh", "刷新左侧目录", p)
                                    .on_click(cx.listener(|s, _, w, cx| s.refresh_catalog(w, cx))),
                            )
                        }),
                )
            }
            Work::Write(a) => {
                if a.is_document() {
                    form = form.child(muted(
                        if a == Action::ReplaceDocument {
                            if ws.engine==2 {"替换会提交完整文档。Solr 可能没有存储全部字段，请核对 Schema。"} else {"替换会提交完整文档。按 ID 读取原文后再编辑，版本发生变化时会拒绝提交。"}
                        } else if a == Action::CreateDocument {
                            "相同 ID 不会被新建文档覆盖。Solr 需要 Schema 中的 uniqueKey。"
                        } else {
                            "删除后无法从客户端撤销，请核对资源和文档 ID。"
                        },
                        p,
                    ));
                }
                if matches!(a, Action::ReplaceDocument | Action::DeleteDocument) {
                    let current = panel.revision.as_ref().is_some_and(|r| {
                        r.matches(&val(&panel.target, cx), &val(&panel.principal, cx))
                    });
                    form = form.child(
                        wrap()
                            .child(
                                action(
                                    "read-original",
                                    if current {
                                        "重新读取原文"
                                    } else {
                                        "按 ID 读取原文"
                                    },
                                    p,
                                )
                                .on_click(cx.listener(|s, _, w, cx| s.read_document(w, cx))),
                            )
                            .child(muted(
                                if current {
                                    "已载入文档，提交时检查版本"
                                } else {
                                    "需要读取当前文档再提交"
                                },
                                p,
                            )),
                    );
                }
                if a.has_body() && (a != Action::ReplaceDocument || panel.revision.is_some()) {
                    form = form.child(edit(&panel.editor, 213., p));
                }
                if ws.engine == 2 {
                    form = form.child(self.commit_line(p, cx));
                }
                form = form.child(
                    wrap()
                        .child(
                            primary(
                                "prepare",
                                if ws.writes_enabled() {
                                    "预览并确认"
                                } else {
                                    "允许本次连接写入…"
                                },
                                p,
                            )
                            .on_click(cx.listener(|s, _, w, cx| s.prepare_write(w, cx))),
                        )
                        .when(ws.writes_enabled(), |b| {
                            b.child(
                                action("access-off", "恢复只读", p)
                                    .on_click(cx.listener(|s, _, w, cx| s.access(w, cx))),
                            )
                        }),
                );
            }
        }
        stack()
            .child(actions)
            .child(form)
            .when_some(panel.overview.as_ref(), |d, summary| {
                d.child(self.render_overview(summary, p, cx))
            })
            .when(panel.page == Tasks, |d| d.child(self.task_board(p, cx)))
    }

    fn transfer_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let ui = self.panel();
        let solr = self.active().engine == 2;
        let mut form = card(p).child(
            wrap().children(
                [("导出查询", false), ("导入文档", true)]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (t, import))| {
                        option(("direction", i), t, ui.import == import, p).on_click(cx.listener(
                            move |s, _, _, cx| {
                                let p = s.panel_mut();
                                p.import = import;
                                p.reviewed = None;
                                p.path = None;
                                p.result = None;
                                p.status.clear();
                                cx.notify();
                            },
                        ))
                    }),
            ),
        );
        if ui.import {
            form = form.child(field("目标资源", &ui.target, p)).child(
                wrap().children(
                    [ImportMode::Append, ImportMode::Replace]
                        .into_iter()
                        .enumerate()
                        .map(|(i, mode)| {
                            option(
                                ("import-mode", i),
                                if i == 0 {
                                    "追加或更新相同 ID"
                                } else {
                                    "清空后替换"
                                },
                                ui.mode == mode,
                                p,
                            )
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.panel_mut().mode = mode;
                                    cx.notify();
                                },
                            ))
                        }),
                ),
            );
            if solr {
                form = form.child(self.commit_line(p, cx));
            }
        } else {
            form=form.child(line().child(item("当前查询目标",self.tab().target.clone(),p))
                .child(field("最大条数（1–10,000）",&ui.count,p)))
                .child(muted("使用当前编辑器的查询与排序，从第一条开始导出。文件保存在所选位置，不覆盖已有文件。",p));
        }
        form = form
            .child(
                wrap().child(muted("文件格式", p)).children(
                    [Format::Json, Format::Csv, Format::Ndjson]
                        .into_iter()
                        .filter(|f| !solr || *f != Format::Ndjson)
                        .enumerate()
                        .map(|(i, format)| {
                            option(
                                ("format", i),
                                format.extension().to_ascii_uppercase(),
                                ui.format == format,
                                p,
                            )
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    let p = s.panel_mut();
                                    p.format = format;
                                    p.result = None;
                                    p.reviewed = None;
                                    p.status.clear();
                                    if !p.import {
                                        p.path = None;
                                    }
                                    cx.notify();
                                },
                            ))
                        }),
                ),
            )
            .child(
                line()
                    .child(
                        action(
                            "choose-path",
                            if ui.import {
                                "选择文件…"
                            } else {
                                "选择位置…"
                            },
                            p,
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.pick_file(w, cx))),
                    )
                    .child(
                        muted(
                            ui.path.as_ref().map_or_else(
                                || "尚未选择".to_string(),
                                |p| p.display().to_string(),
                            ),
                            p,
                        )
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                    ),
            )
            .when(ui.format == Format::Csv, |b| {
                b.child(muted(
                    "CSV 按 UTF-8 读写，导入保留字符串。导出时为潜在公式文本添加单引号。",
                    p,
                ))
            });
        if ui.import {
            form = form.child(
                wrap()
                    .child(
                        action("scan", "重新预览", p)
                            .on_click(cx.listener(|s, _, w, cx| s.scan(w, cx))),
                    )
                    .child(
                        primary(
                            "begin-import",
                            if self.active().writes_enabled() {
                                "确认导入…"
                            } else {
                                "允许本次连接写入…"
                            },
                            p,
                        )
                        .on_click(cx.listener(|s, _, w, cx| {
                            if !s.active().writable {
                                s.access(w, cx);
                            } else {
                                s.request_import(w, cx);
                            }
                        })),
                    ),
            );
        } else {
            form = form.child(
                line().child(
                    primary("begin-export", "导出", p)
                        .on_click(cx.listener(|s, _, w, cx| s.export(w, cx))),
                ),
            );
        }
        form
    }
    fn backup_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let ui = self.panel();
        if !self.shelf.store.persistent() {
            return card(p)
                .child(heading("本机配置库不可用"))
                .child(muted(self.shelf.warning.clone(), p));
        }
        stack().child(card(p)
            .child(heading("创建本机加密备份"))
            .child(muted("保存连接信息、分组、收藏和外观。仅限本机当前 Windows 账户恢复，备份不含密码、凭据密文或查询结果。请选择新的 .sdbpad 文件名。",p))
            .child(wrap()
                .child(option("include-records",if ui.include_records {"✓ 包含草稿和历史"} else {"同时备份草稿和历史"},ui.include_records,p)
                    .on_click(cx.listener(|s,_,_,cx|{
                        s.panel_mut().include_records = !s.panel().include_records;
                        cx.notify();
                    })))
                .child(action("archive-save","保存加密备份…",p)
                    .on_click(cx.listener(|s,_,w,cx|{
                        s.panel_mut().saving_backup=true;
                        s.pick_file(w,cx)
                    })))))
        .child(card(p)
            .child(heading("预演并复制选定的配置"))
            .child(muted("可单选加密备份，或同时选择旧版 connections.json、dsl-favorites.json、query-workbench.json 和主题 JSON 副本。仅读取选定文件。",p))
            .child(muted("工作台副本需同时选中对应的连接副本。只为新连接复制草稿和历史。已有连接保持原样，同名冲突时整批停止。不会复制密码。",p))
            .child(wrap()
                .child(primary("select-backup","选择副本并预演…",p).on_click(cx.listener(|s,_,w,cx|{
                    s.panel_mut().saving_backup=false;
                    s.pick_file(w,cx)
                })))
                .when(ui.backup.as_ref().is_some_and(|b|!b.items.is_empty()),|b|b.child(action("copy-backup","确认复制…",p)
                    .on_click(cx.listener(|s,_,w,cx|{
                        let detail=s.panel().status.clone();
                        s.panel_mut().prompt(Confirm::Copy,"将清单中的记录复制到原生客户端",detail,"",w,cx);
                    }))))
                .when(self.shelf.undo.as_ref().is_some_and(|u|self.shelf.store.can_undo(u)),|b|b.child(action("undo-backup","撤销上次复制…",p).text_color(p.danger)
                    .on_click(cx.listener(|s,_,w,cx|s.panel_mut().prompt(Confirm::Undo,"撤销上次复制","恢复复制前的本地状态，保留所有来源文件。","",w,cx)))))))
    }
}
