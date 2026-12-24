use super::*;

impl Workbench {
    pub(super) fn parameters_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let ui = self.panel();
        let Some(args) = &ui.parameters else {
            return stack()
                .child(card(p)
                    .child(heading("把常用查询保存成模板"))
                    .child(muted("在查询中用参数对象代替一个完整值。可以在多个位置使用同一个参数。",p))
                    .child(div().p(px(12.)).rounded(px(5.)).bg(p.sidebar)
                        .child(r#"{"$param":"城市","type":"text","default":"北京"}"#))
                    .child(muted("支持 text 文本、integer 整数、number 数值和 boolean 布尔值。可省略 default，最多 16 个参数。",p))
                    .child(muted("编辑后可在「收藏与历史」保存。下次打开收藏时先填写参数，只有点击运行才会发起查询。",p))
                    .child(wrap().child(primary("template-example","在新标签打开示例",p)
                        .on_click(cx.listener(|s,_,w,cx|s.edit_template(true,w,cx))))));
        };
        let title = if args.source.title.is_empty() {
            "当前查询"
        } else {
            &args.source.title
        };
        let target = if args.source.target.is_empty() {
            "待选择"
        } else {
            &args.source.target
        };
        let mut controls = stack();
        for (spec, state) in args.template.fields().zip(&args.fields) {
            let help = match spec.kind {
                query::template::Kind::Boolean => "true / false",
                _ => spec.kind.label(),
            };
            controls = controls
                .child(field(format!("{}   ·   {}", spec.name, help), state, p).flex_none());
        }
        let ready = args.preview.is_some() && ui.result.is_some();
        stack().child(
            card(p)
                .child(
                    line()
                        .child(item(title.to_owned(), format!("目标   ·   {target}"), p))
                        .child(
                            action("template-edit", "编辑原模板", p)
                                .on_click(cx.listener(|s, _, w, cx| s.edit_template(false, w, cx))),
                        ),
                )
                .child(controls)
                .child(muted(
                    "每个参数仅替换一个完整的 JSON 值。同名参数会一起更新。",
                    p,
                ))
                .child(
                    wrap()
                        .child(
                            primary("template-preview", "预览请求", p)
                                .on_click(cx.listener(|s, _, w, cx| s.fill_template(false, w, cx))),
                        )
                        .when(ready, |d| {
                            d.child(
                                action("template-apply", "在新标签打开", p).on_click(
                                    cx.listener(|s, _, w, cx| s.fill_template(true, w, cx)),
                                ),
                            )
                        }),
                ),
        )
    }
}
