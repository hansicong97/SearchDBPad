use super::*;
use task_list::Phase;

impl Workbench {
    pub(super) fn task_board(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let tasks = &self.active().tasks.rows;
        let pending = tasks.iter().filter(|r| r.phase.pending()).count();
        let mut body = card(p)
            .child(
                line()
                    .child(heading("本次连接的任务"))
                    .child(spread())
                    .child(muted(
                        format!("共 {} 个   ·   {} 个待完成", tasks.len(), pending),
                        p,
                    )),
            )
            .child(muted(
                if tasks.is_empty() {
                    "暂无任务。可提交重建、按查询更新或删除，也可用任务 ID 查询状态。"
                } else {
                    "此页会轮询待完成任务，最多保留 80 条。关闭页面不会停止服务端任务。"
                },
                p,
            ));
        if !tasks.is_empty() {
            body = body.child(
                Input::new(&self.panel().filter)
                    .prefix(I::Search)
                    .cleanable(true),
            );
        }
        let filter = val(&self.panel().filter, cx).to_lowercase();
        for (i, r) in tasks.iter().enumerate() {
            if !format!("{} {} {}", r.id, r.label, r.phase.title())
                .to_lowercase()
                .contains(&filter)
            {
                continue;
            }
            let color = match r.phase {
                Phase::Failed => p.danger,
                Phase::Unknown | Phase::Cancelled => p.muted,
                _ => p.accent,
            };
            let id = r.id.clone();
            let cancel_id = r.id.clone();
            body = body.child(
                stack()
                    .gap(px(3.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(p.border)
                    .child(
                        line()
                            .child(
                                div()
                                    .text_color(color)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(r.phase.title()),
                            )
                            .child(item(r.label.clone(), r.id.clone(), p))
                            .child(action(("task-status", i), "查看状态", p).on_click(
                                cx.listener(move |s, _, w, cx| s.task_action(&id, false, w, cx)),
                            ))
                            .when(
                                r.cancellable
                                    && matches!(r.phase, Phase::Running | Phase::Accepted),
                                |d| {
                                    d.child(
                                        action(("task-stop", i), "请求停止", p)
                                            .text_color(p.danger)
                                            .on_click(cx.listener(move |s, _, w, cx| {
                                                s.task_action(&cancel_id, true, w, cx)
                                            })),
                                    )
                                },
                            ),
                    )
                    .when(!r.counts.is_empty(), |d| {
                        d.child(muted(r.counts.clone(), p))
                    }),
            );
        }
        body
    }
}
