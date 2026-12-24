use super::*;
use crate::studio::overview::{Overview, PER_PAGE};

fn cell(v: String, position: usize, p: Palette, heading: bool) -> Div {
    let color = match v.as_str() {
        "未分配" | "主分片异常" => p.danger,
        "健康" | "已打开" | "已启动" | "主分片" => p.accent,
        _ if heading => p.muted,
        _ => p.ink,
    };
    div()
        .min_w_0()
        .truncate()
        .flex_grow(1.)
        .flex_basis(px(0.))
        .when(position == 0, |d| {
            d.flex_basis(px(95.)).font_weight(FontWeight::MEDIUM)
        })
        .text_color(color)
        .child(v)
}
impl Workbench {
    pub(super) fn render_overview(
        &self,
        table: &Overview,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let ui = self.panel();
        let mut view = card(p);
        if !table.metrics.is_empty() {
            let metrics = wrap()
                .gap(px(12.))
                .children(table.metrics.iter().map(|(key, v)| {
                    let color = match v.as_str() {
                        "主分片异常" => p.danger,
                        "健康" => p.accent,
                        _ => p.ink,
                    };
                    stack()
                        .min_w(px(118.))
                        .flex_1()
                        .gap(px(4.))
                        .child(muted(*key, p))
                        .child(
                            div()
                                .text_size(px(17.))
                                .text_color(color)
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(v.clone()),
                        )
                }));
            view = view.child(metrics);
        }
        if table.columns.is_empty() {
            return view;
        }
        let filter = val(&ui.filter, cx).to_lowercase();
        let rows = table
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.key.contains(&filter))
            .collect::<Vec<_>>();
        let pages = rows.len().div_ceil(PER_PAGE).max(1);
        let page = table.page.min(pages - 1);
        let links = table.rows.iter().any(|r| r.link.is_some());
        let navigation = |next: bool, cx: &mut Context<Self>| {
            let enabled = if next { page + 1 < pages } else { page > 0 };
            let title = if next { "下一页" } else { "上一页" };
            action(("overview-page", usize::from(next)), title, p)
                .when(!enabled, |d| d.opacity(0.45).cursor_default())
                .when(enabled, |d| {
                    d.on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(table) = &mut s.panel_mut().overview {
                            table.page = if next {
                                page + 1
                            } else {
                                page.saturating_sub(1)
                            };
                            cx.notify();
                        }
                    }))
                })
        };
        let top = wrap()
            .child(heading(format!("{} 项", rows.len())))
            .child(
                div()
                    .w(px(214.))
                    .child(Input::new(&ui.filter).prefix(I::Search).cleanable(true)),
            )
            .child(spread())
            .when(pages > 1, |d| {
                d.child(navigation(false, cx))
                    .child(muted(format!("{} / {pages}", page + 1), p))
                    .child(navigation(true, cx))
            });
        view = view.child(top);
        if rows.is_empty() {
            return view.child(muted(
                if filter.is_empty() {
                    "暂无数据"
                } else {
                    "无匹配项"
                },
                p,
            ));
        }
        let mut table_view = stack()
            .gap(px(0.))
            .min_w(px(105.
                + 76. * table.columns.len() as f32
                + if links { 92. } else { 0. }))
            .child(
                line()
                    .bg(p.sidebar)
                    .rounded(px(4.))
                    .px(px(9.))
                    .h(px(30.))
                    .children(
                        table
                            .columns
                            .iter()
                            .enumerate()
                            .map(|(i, v)| cell(v.to_string(), i, p, true)),
                    )
                    .when(links, |d| d.child(muted("操作", p).w(px(88.)))),
            );
        for (idx, row) in rows.into_iter().skip(page * PER_PAGE).take(PER_PAGE) {
            table_view = table_view.child(
                line()
                    .px(px(9.))
                    .h(px(38.))
                    .border_b_1()
                    .border_color(p.border)
                    .hover(move |d| d.bg(p.surface))
                    .children(
                        row.values
                            .iter()
                            .enumerate()
                            .map(|(i, v)| cell(v.clone(), i, p, false)),
                    )
                    .when(links, |d| {
                        d.child(div().w(px(88.)).when_some(row.link.clone(), |d, link| {
                            d.child(
                                action(("overview-link", idx), link.label(), p)
                                    .text_color(p.accent)
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.overview_link(link.clone(), w, cx)
                                    })),
                            )
                        }))
                    }),
            );
        }
        view.child(
            div()
                .id("overview-table")
                .w_full()
                .overflow_x_scroll()
                .child(table_view),
        )
        .when(table.truncated, |d| {
            d.child(muted("表格只展示前 20,000 项，详细响应见下方。", p))
        })
    }
}
