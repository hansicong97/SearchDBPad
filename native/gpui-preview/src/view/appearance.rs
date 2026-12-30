use super::*;
impl Workbench {
    fn save_count_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || !self.sheet {
            return;
        }
        let Some(panel) = &self.panel else { return };
        self.display.solr_count = match panel.solr_mode {
            0 => None,
            1 => Some(DisplaySettings::EXACT),
            _ => {
                let Some(n) = DisplaySettings::threshold(&panel.count.read(cx).value()) else {
                    panel.count.update(cx, |input, cx| input.focus(w, cx));
                    return;
                };
                Some(n)
            }
        };
        self.store_appearance(cx);
        self.close_panel(w, cx);
    }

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
        let panel = self.panel.as_ref().unwrap();
        let mode = panel.solr_mode;
        let invalid =
            mode == 2 && DisplaySettings::threshold(&panel.count.read(cx).value()).is_none();
        let explanation = match mode {
            1 => "尽量统计全部匹配记录。数据量大时，查询可能更慢。",
            2 => "达到阈值后允许跳过部分计数，实际结果仍可能精确。",
            _ => "沿用服务器的计数设置。",
        };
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
                    .h(px(700.))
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
                            )
                            .child(
                                column()
                                    .py(px(12.))
                                    .gap(px(8.))
                                    .child(row().flex_wrap().gap(px(6.))
                                        .child(bold("Solr 匹配总数"))
                                        .child(spacer())
                                        .child(choice("solr-count", &["跟随服务端", "优先精确", "允许近似"], mode,
                                            |s,i,_,_| {
                                                if let Some(panel) = &mut s.panel { panel.solr_mode = i; }
                                            })))
                                    .child(div().text_size(px(12.)).text_color(p.muted).child(explanation))
                                    .when(mode == 2, |b| b.child(row().gap(px(10.)).flex_wrap()
                                        .child("精确计数阈值")
                                        .child(div().w(px(142.)).child(Input::new(&panel.count).aria_label("精确计数阈值")))
                                        .child(div().text_size(px(12.)).text_color(if invalid {p.danger} else {p.muted})
                                            .child(if invalid {"请输入 1 至 2147483646 的整数"} else {"1 至 2147483646 的整数"}))))
                                    .child(div().text_size(px(12.)).text_color(p.muted)
                                        .child("点击「完成」保存计数设置，仅用于新打开的 Solr 9 浏览标签。"))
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
                                    if let Some(panel) = &mut s.panel {
                                        panel.solr_mode = 0;
                                        panel.count.update(cx, |e,cx| e.set_value("10000",w,cx));
                                    }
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
                                        "其他设置自动保存"
                                    } else {
                                        "未保存 · 请检查本机配置"
                                    }),
                            )
                            .child(
                                p.primary_button("finish-settings")
                                    .px(px(20.))
                                    .child("完成")
                                    .when(invalid, |d| d.tab_stop(false).opacity(0.45).cursor_default())
                                    .on_click(cx.listener(|s, _, w, cx| s.save_count_settings(w, cx))),
                            ),
                    ),
            )
    }
}
