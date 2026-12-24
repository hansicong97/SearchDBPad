use super::*;
use crate::grid::Adjust;

impl Workbench {
    pub(super) fn column_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let grid = &self.tab().grid;
        let count = grid.options().count();
        let needle = val(&self.panel().filter, cx).to_lowercase();
        let mut body=card(p)
            .child(wrap().child(heading(format!("显示 {} / {count} 列",grid.visible_columns())))
                .child(spread())
                .child(action("column-reset","恢复默认",p).on_click(cx.listener(|s,_,_,cx|{
                    s.tab_mut().grid.adjust("",Adjust::Reset);cx.notify();
                })))
                .child(primary("column-back","查看表格",p).on_click(cx.listener(|s,_,w,cx|s.close_panel(w,cx)))))
            .child(muted("设置仅用于当前标签和目标。拖动表头右侧可调宽，双击还原。可固定多个字段，窗口较窄时只固定放得下的列。",p));
        if count == 0 {
            return body.child(muted(
                "请先查询含字段的文档。没有可显示字段时，可在 JSON 中查看响应。",
                p,
            ));
        }
        body = body.child(Input::new(&self.panel().filter).cleanable(true));
        let mut n = 0usize;
        for (i, (key, on, fixed, width)) in grid.options().enumerate() {
            if !key.to_lowercase().contains(&needle) {
                continue;
            }
            n += 1;
            let button = |id: &'static str, title: &'static str, selected: bool, adjust: Adjust| {
                let key = key.to_string();
                option((id, i), title, selected, p).on_click(cx.listener(move |s, _, _, cx| {
                    s.tab_mut().grid.adjust(&key, adjust);
                    cx.notify();
                }))
            };
            let row = line()
                .gap(px(5.))
                .py(px(5.))
                .border_b_1()
                .border_color(p.border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family("Consolas")
                        .truncate()
                        .child(key.to_owned()),
                )
                .child(button(
                    "column-toggle",
                    if on { "显示" } else { "隐藏" },
                    on,
                    Adjust::Toggle,
                ))
                .child(button(
                    "column-freeze",
                    if fixed { "已固定" } else { "固定" },
                    fixed,
                    Adjust::Pin,
                ))
                .child(button("column-less", "−", false, Adjust::Width(-24)))
                .child(muted(format!("{width:.0} px"), p).w(px(53.)).text_center())
                .child(button("column-more", "+", false, Adjust::Width(24)));
            body = body.child(row);
        }
        if n == 0 {
            body = body.child(muted("没有匹配的字段", p));
        }
        if count >= 32 {
            body = body.child(muted(
                "列表最多提供前 256 个字段，表格同时展示 32 列。完整内容可在 JSON 中查看。",
                p,
            ));
        }
        body
    }

    pub(super) fn compare_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let tab = self.tab();
        let has = tab.pinned.is_some();
        let success = tab.state == Status::Success;
        let mut head=card(p)
            .child(wrap().child(heading("同一目标的两次查询"))
                .child(spread())
                .when(success,|b|b.child(primary("pin",if has{"将当前结果设为 A"}else{"固定为 A"},p)
                    .on_click(cx.listener(|s,_,_,cx|s.pin(cx)))))
                .when(has,|b|b.child(action("unpin","移除 A",p).on_click(cx.listener(|s,_,_,cx|{
                    s.tab_mut().pinned=None;s.panel_mut().result=None;s.panel_mut().difference=None;cx.notify();
                })))))
            .child(muted(if has{
                "每次取当前页前 100 条。修改条件或翻页后可在这里比较。数据或排序可能变化，移入移出只代表这两页的差异。"
            }else{
                "先固定 A，再返回当前标签修改查询并运行 B。固定结果只在当前会话有效。"
            },p));
        let summary =
            |label: &'static str, count: u64, lower: bool, at: String, took: u64, n: usize| {
                stack()
                    .gap(px(5.))
                    .flex_1()
                    .min_w(px(178.))
                    .p(px(14.))
                    .bg(p.surface)
                    .rounded(px(6.))
                    .child(muted(label, p))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(21.))
                            .child(format!("{}{} 条", if lower { "≥ " } else { "" }, count)),
                    )
                    .child(muted(format!("本页取 {n} 条   ·   服务端 {took} ms"), p))
                    .child(muted(at, p))
            };
        let mut pair = wrap();
        if let Some(a) = &tab.pinned {
            pair = pair.child(summary(
                "A   已固定",
                a.count,
                a.relation == "gte",
                a.at.clone(),
                a.took,
                a.rows,
            ));
        }
        if success {
            let raw = tab.grid.payload();
            pair = pair.child(summary(
                if has {
                    "B   当前结果"
                } else {
                    "当前结果"
                },
                raw["total"].as_u64().unwrap_or(0),
                raw["totalRelation"] == "gte",
                tab.sample_time.clone().unwrap_or_default(),
                raw["took"].as_u64().unwrap_or(0),
                raw["hits"].as_array().map_or(0, |v| v.len().min(100)),
            ));
        } else {
            pair = pair.child(muted("请先运行查询", p));
        }
        head = head.child(pair);
        let Some(diff) = &self.panel().difference else {
            return head;
        };
        let keys = diff["请求变化"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["字段"].as_str())
            .collect::<Vec<_>>();
        head = head.child(
            line().child(heading("参数变化")).child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(p.accent)
                    .child(if keys.is_empty() {
                        "请求相同".into()
                    } else {
                        keys.join("   ·   ")
                    }),
            ),
        );
        if let Some(msg) = diff["提示"].as_str() {
            return head.child(muted(msg.to_owned(), p));
        }
        let mut cards = wrap().items_start();
        for (field, colour) in [("移入", p.accent), ("移出", p.danger), ("排名变化", p.ink)]
        {
            let values = diff[field].as_array().map_or(&[][..], Vec::as_slice);
            let mut col = stack()
                .min_w(px(140.))
                .flex_1()
                .gap(px(5.))
                .bg(p.surface)
                .rounded(px(6.))
                .p(px(12.))
                .child(heading(format!("{field}   {}", values.len())).text_color(colour));
            for value in values.iter().take(5) {
                let line = if let Some(id) = value["ID"].as_str() {
                    format!("{}   {} → {}", id, value["A"], value["B"])
                } else {
                    format!(
                        "{}   /   {}",
                        value[0].as_str().unwrap_or(""),
                        value[1].as_str().unwrap_or("")
                    )
                };
                col = col.child(div().truncate().text_size(px(12.)).child(line));
            }
            if values.len() > 5 {
                col = col.child(muted("其余项见下方详情", p));
            }
            cards = cards.child(col);
        }
        head.child(cards)
    }
}
