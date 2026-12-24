use super::*;
impl Workbench {
    pub(super) fn settings_sheet(&self, p: Palette, cx: &Context<Self>) -> Div {
        let choice =
            |group: &'static str,
             labels: &'static [&'static str],
             current: usize,
             set: fn(&mut Workbench, usize, &mut Window, &mut Context<Workbench>)| {
                row()
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .rounded(px(8.))
                    .p(px(3.))
                    .children(labels.iter().enumerate().map(|(index, label)| {
                        row()
                            .id((group, index))
                            .aria_label(*label)
                            .tab_index(0)
                            .h(px(27.))
                            .px(px(15.))
                            .rounded(px(6.))
                            .text_size(px(12.))
                            .cursor_pointer()
                            .focus_visible(move |b| b.bg(p.soft))
                            .when(current == index, |b| {
                                b.bg(p.raised).shadow_sm().text_color(p.accent)
                            })
                            .hover(move |b| b.text_color(p.accent))
                            .child(*label)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                set(s, index, w, cx);
                                s.store_appearance(cx);
                                cx.notify()
                            }))
                    }))
            };
        let line = |title: &'static str, summary: &'static str| {
            row()
                .h(px(65.))
                .border_b_1()
                .border_color(p.border)
                .child(
                    column()
                        .gap(px(5.))
                        .child(bold(title))
                        .child(div().text_color(p.muted).text_size(px(12.)).child(summary)),
                )
                .child(spacer())
        };
        let section =
            |title: &'static str| row().h(px(43.)).text_color(p.accent).child(bold(title));
        let settings = self.display;
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x15182055))
            .flex()
            .justify_center()
            .items_center()
            .child(
                column()
                    .w(px(644.))
                    .max_w(relative(0.95))
                    .h(px(550.))
                    .max_h(relative(0.94))
                    .rounded(px(16.))
                    .bg(p.raised)
                    .shadow_lg()
                    .child(
                        row()
                            .h(px(54.))
                            .px(px(23.))
                            .border_b_1()
                            .border_color(p.border)
                            .gap(px(9.))
                            .child(I::Settings2)
                            .child(bold("设置").text_size(px(15.)))
                            .child(spacer())
                            .child(
                                p.button("quit-settings")
                                    .aria_label("关闭设置")
                                    .child(I::Close)
                                    .on_click(cx.listener(|s, _, w, cx| s.close_panel(w, cx))),
                            ),
                    )
                    .child(
                        div()
                            .id("appearance-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(24.))
                            .child(section("工作台外观"))
                            .child(line("颜色模式", "可跟随系统自动切换浅色和深色。").child(
                                choice(
                                    "color",
                                    &["跟随系统", "浅色", "深色"],
                                    self.layout.theme,
                                    |s, i, w, cx| s.theme(i, w, cx),
                                ),
                            ))
                            .child(line("顶部工具栏", "悬停查看连接操作名称。").child(choice(
                                "icons",
                                &["图标和文字", "仅图标"],
                                settings.icons as usize,
                                |s, i, _, _| s.display.icons = i == 1,
                            )))
                            .child(section("数据浏览"))
                            .child(line("表格行高", "调整每行数据的上下间距。").child(choice(
                                "density",
                                &["紧凑", "标准", "宽松"],
                                settings.density,
                                |s, i, _, _| s.display.density = i,
                            )))
                            .child(
                                line("显示字段类型", "在列名下方显示已读取的字段类型。").child(
                                    choice(
                                        "types",
                                        &["关闭", "开启"],
                                        settings.types as usize,
                                        |s, i, _, _| s.display.types = i == 1,
                                    ),
                                ),
                            )
                            .child(
                                line("默认每页条数", "仅用于新打开的浏览标签。").child(choice(
                                    "size",
                                    &["20 条", "50 条", "100 条"],
                                    [20, 50, 100]
                                        .iter()
                                        .position(|n| *n == settings.page)
                                        .unwrap_or(1),
                                    |s, i, _, _| s.display.page = [20, 50, 100][i],
                                )),
                            ),
                    )
                    .child(
                        row()
                            .h(px(58.))
                            .bg(p.surface)
                            .border_t_1()
                            .border_color(p.border)
                            .px(px(14.))
                            .gap(px(7.))
                            .child(p.button("defaults").child("恢复默认").on_click(cx.listener(
                                |s, _, w, cx| {
                                    s.display = DisplaySettings::default();
                                    s.theme(0, w, cx)
                                },
                            )))
                            .child(p.button("more-settings").child("本机数据与帮助").on_click(
                                cx.listener(|s, _, w, cx| s.open_panel(Page::Preferences, w, cx)),
                            ))
                            .child(spacer())
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(if self.shelf.warning.is_empty() {
                                        p.muted
                                    } else {
                                        p.danger
                                    })
                                    .child(if self.shelf.warning.is_empty() {
                                        "自动保存到本机"
                                    } else {
                                        "未保存 · 请检查本机配置"
                                    }),
                            )
                            .child(
                                p.button("finish-settings")
                                    .px(px(20.))
                                    .bg(rgb(0x285dda))
                                    .text_color(rgb(0xffffff))
                                    .child("完成")
                                    .on_click(cx.listener(|s, _, w, cx| s.close_panel(w, cx))),
                            ),
                    ),
            )
    }
}
