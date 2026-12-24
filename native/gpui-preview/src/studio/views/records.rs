use super::*;

impl Workbench {
    pub(super) fn record_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let ui = self.panel();
        let db = self.shelf.store.read();
        let owner = self.owner(cx).unwrap_or("");
        let profile = db.profile(owner).ok();
        let mut body = stack().child(
            card(p)
                .child(heading("当前标签"))
                .child(
                    wrap()
                        .child(field("标签名称", &ui.field, p))
                        .child(
                            action("rename-tab", "重命名", p)
                                .on_click(cx.listener(|s, _, _, cx| s.rename(cx))),
                        )
                        .child(field("收藏名称", &ui.principal, p))
                        .child(
                            primary(
                                "favorite",
                                if ui.editing.is_some() {
                                    "用当前查询更新"
                                } else {
                                    "保存收藏"
                                },
                                p,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.save_favorite(cx))),
                        )
                        .when(ui.editing.is_some(), |b| {
                            b.child(action("clear-edit", "取消更新", p).on_click(cx.listener(
                                |s, _, _, cx| {
                                    s.panel_mut().editing = None;
                                    cx.notify();
                                },
                            )))
                        }),
                )
                .child(muted(
                    if profile.is_some() {
                        "收藏包含此查询的正文和目标，保存在当前连接下。"
                    } else {
                        "未保存连接的 DSL 收藏在本机共享，打开后请确认目标。"
                    },
                    p,
                )),
        );
        if let Some(profile) = profile {
            let prefs = profile.prefs;
            let history = match prefs.history {
                History::Off => "历史记录 · 关闭",
                History::Summary => "历史记录 · 摘要",
                History::Full => "历史记录 · 含正文",
            };
            let id = profile.id.clone();
            let drafts = id.clone();
            body=body.child(card(p).child(heading("记录偏好")).child(wrap()
                .child(option("history-mode",history,prefs.history!=History::Off,p).on_click(cx.listener(|s,_,w,cx|s.preferences(false,w,cx))))
                .child(option("save-drafts",if prefs.drafts{"自动保存草稿 · 开"}else{"自动保存草稿 · 关"},prefs.drafts,p)
                    .on_click(cx.listener(|s,_,w,cx|s.preferences(true,w,cx))))
                .child(action("wipe-history","清空本连接历史",p).text_color(p.danger).on_click(cx.listener(move|s,_,w,cx|s.erase(Erase::History(id.clone()),w,cx))))
                .child(action("wipe-drafts","清除草稿",p).text_color(p.danger).on_click(cx.listener(move|s,_,w,cx|s.erase(Erase::Drafts(drafts.clone()),w,cx)))))
                .when(!self.active().draft_warning.is_empty(), |v| v.child(muted(self.active().draft_warning.clone(),p).text_color(p.danger)))
                .child(muted("草稿包括编辑器和未提交的查询条件。历史只记录已执行的请求，不保存结果。正文与草稿可能含业务数据，关闭后保留旧记录。",p)));
        } else {
            body = body.child(muted("保存连接后可按连接启用草稿和历史。默认不记录。", p));
        }
        let mut list = card(p).child(
            wrap()
                .children(
                    [
                        (View::Favorites, "收藏"),
                        (View::History, "历史"),
                        (View::Drafts, "草稿"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (v, label))| {
                        option(("saved-view", i), label, ui.view == v, p).on_click(cx.listener(
                            move |s, _, _, cx| {
                                let p = s.panel_mut();
                                p.view = v;
                                p.record_page = 0;
                                p.result = None;
                                cx.notify();
                            },
                        ))
                    }),
                )
                .child(spread())
                .child(
                    div()
                        .w(px(211.))
                        .child(Input::new(&ui.filter).cleanable(true)),
                ),
        );
        let filter = val(&ui.filter, cx).to_lowercase();
        let mut rows = vec![];
        match ui.view {
            View::Favorites => {
                for f in db
                    .favorites(owner)
                    .filter(|f| self.active().engine != 2 || !f.owner.is_empty())
                {
                    rows.push((
                        &f.text,
                        f.text.title.clone(),
                        format!(
                            "{}   ·   {}",
                            f.text.target,
                            if f.owner.is_empty() {
                                "共享 DSL"
                            } else {
                                "此连接"
                            }
                        ),
                        Some((f.id.clone(), f.owner.clone())),
                    ));
                }
            }
            View::History => {
                if !owner.is_empty() {
                    let mut filters = wrap();
                    if !self.tab().target.is_empty() {
                        filters = filters.child(
                            option("current-target", "仅当前目标", ui.target_only, p).on_click(
                                cx.listener(|s, _, _, cx| {
                                    let ui = s.panel_mut();
                                    ui.target_only = !ui.target_only;
                                    ui.record_page = 0;
                                    cx.notify();
                                }),
                            ),
                        );
                    }
                    for (i, (source, title)) in [
                        (None, "全部方式"),
                        (Some(false), "手写查询"),
                        (Some(true), "条件查询"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        filters = filters.child(
                            option(("history-kind", i), title, ui.from_form == source, p).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    let ui = s.panel_mut();
                                    ui.from_form = source;
                                    ui.record_page = 0;
                                    cx.notify();
                                }),
                            ),
                        );
                    }
                    list = list.child(filters);
                }
                for entry in db.history(owner) {
                    if (ui.target_only && entry.text.target != self.tab().target)
                        || ui.from_form.is_some_and(|v| v != entry.text.from_form)
                    {
                        continue;
                    }
                    let method = if entry.text.from_form {
                        "条件查询"
                    } else if self.active().engine == 2 {
                        "Solr 参数"
                    } else {
                        "DSL"
                    };
                    let stats = entry.hit_label();
                    let label = format!(
                        "{}  ·  {}  ·  {method}  {stats}",
                        entry.outcome.label(),
                        entry.text.target,
                    );
                    let server = entry
                        .server_ms
                        .map_or(String::new(), |ms| format!("   服务端 {ms} ms"));
                    let detail = format!(
                        "{}  ·  {}  {}  ·  {} ms{server}",
                        entry.when(),
                        entry.text.title,
                        if entry.text.body.is_empty() {
                            "仅摘要"
                        } else {
                            "含正文"
                        },
                        entry.elapsed,
                    );
                    rows.push((
                        &entry.text,
                        label,
                        detail,
                        Some((entry.id.clone(), entry.owner.clone())),
                    ));
                }
            }
            View::Drafts => {
                for (i, t) in db.drafts(owner).iter().enumerate() {
                    rows.push((
                        t,
                        if t.title.is_empty() {
                            format!("草稿 {}", i + 1)
                        } else {
                            t.title.clone()
                        },
                        if t.condition.is_some() {
                            format!("{}  ·  含未提交的查询条件", t.target)
                        } else {
                            t.target.clone()
                        },
                        None,
                    ));
                }
            }
        }
        rows.retain(|(_, title, meta, _)| {
            format!("{title} {meta}").to_lowercase().contains(&filter)
        });
        const LIMIT: usize = 20;
        let total = rows.len();
        let pages = total.div_ceil(LIMIT).max(1);
        let page = ui.record_page.min(pages - 1);
        let shown = rows
            .into_iter()
            .enumerate()
            .skip(page * LIMIT)
            .take(LIMIT)
            .collect::<Vec<_>>();
        if shown.is_empty() {
            return body.child(list.child(muted("没有匹配的记录", p)));
        }
        let mut nav = wrap().child(muted(
            format!("共 {total} 条  ·  {}/{} 页", page + 1, pages),
            p,
        ));
        if page > 0 {
            nav = nav.child(action("record-previous", "上一页", p).on_click(cx.listener(
                move |s, _, _, cx| {
                    s.panel_mut().record_page = page - 1;
                    cx.notify();
                },
            )));
        }
        if page + 1 < pages {
            nav = nav.child(action("record-next", "下一页", p).on_click(cx.listener(
                move |s, _, _, cx| {
                    s.panel_mut().record_page = page + 1;
                    cx.notify();
                },
            )));
        }
        if ui.view == View::History {
            let owner = owner.to_owned();
            let ids = shown
                .iter()
                .filter_map(|(_, (_, _, _, id))| id.as_ref().map(|(id, _)| id.clone()))
                .collect::<Vec<_>>();
            nav = nav.child(
                action("remove-shown", format!("删除本页 {} 条", ids.len()), p)
                    .text_color(p.danger)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.erase(Erase::Displayed(owner.clone(), ids.clone()), w, cx)
                    })),
            );
        }
        list = list.child(nav);
        for (i, (text, title, meta, id)) in shown {
            let mut record = line().child(item(title, meta, p));
            if !text.body.is_empty() || text.condition.is_some() || ui.view == View::Drafts {
                let open = Arc::new(text.clone());
                let see = open.clone();
                let label = if text.body.contains("\"$param\"") {
                    "填写参数"
                } else {
                    "新标签打开"
                };
                record = record
                    .child(
                        action(("view-record", i), "查看", p)
                            .on_click(cx.listener(move |s, _, _, cx| s.see_record(&see, cx))),
                    )
                    .child(action(("use-record", i), label, p).on_click(
                        cx.listener(move |s, _, w, cx| s.use_record((*open).clone(), w, cx)),
                    ));
            }
            if let Some((id, owner)) = id {
                let view = ui.view;
                if view == View::Favorites {
                    let edit = (id.clone(), owner.clone());
                    let name = text.title.clone();
                    let modify = action(("edit-record", i), "更新", p).on_click(cx.listener(
                        move |s, _, w, cx| {
                            s.panel_mut().editing = Some(edit.clone());
                            set(&s.panel().principal, &name, w, cx);
                            s.panel().principal.update(cx, |e, cx| e.focus(w, cx));
                            s.message(
                                "将使用当前工作台查询覆盖该收藏。请核对名称后点击上方更新。",
                                cx,
                            );
                        },
                    ));
                    record = record.child(modify);
                }
                record = record.child(
                    action(("remove-record", i), "删除", p)
                        .text_color(p.danger)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let item = if view == View::Favorites {
                                Erase::Favorite(owner.clone(), id.clone())
                            } else {
                                Erase::Entry(owner.clone(), id.clone())
                            };
                            s.erase(item, w, cx);
                        })),
                );
            }
            list = list.child(record);
        }
        body.child(list)
    }
}
