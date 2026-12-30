//! The top-level close button has the same data-loss protections as closing
//! an individual tab. The prompt deliberately has no "accept" keyboard shortcut.
use super::*;
pub(super) struct ExitPrompt {
    notes: Vec<String>,
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    retry: bool,
}
impl Workbench {
    pub(super) fn request_exit(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.exit.is_some() {
            return false;
        }
        if let Some(owner) = self.spaces.iter().find(|s| s.transferring()) {
            self.panel_error(
                format!(
                    "连接「{}」仍有文件任务，请等待完成或在该连接上停止任务后再退出",
                    owner.title(cx)
                ),
                cx,
            );
            return false;
        }
        if self.panel.as_ref().is_some_and(Panel::busy) {
            self.panel_error("任务尚未结束，请等待完成或先停止任务", cx);
            return false;
        }
        if self.composing(w, cx) || self.modal_composing(w, cx) {
            self.panel_error("请先完成输入法组词，再关闭工作台", cx);
            return false;
        }
        self.remember_condition(cx);
        self.collect_drafts(cx);
        let mut notes = vec![];
        let failure = self.shelf.store.flush().err();
        if let Some(error) = failure {
            self.shelf.warning = format!("未能保存配置 · {}", error.message());
            notes.push(self.shelf.warning.clone());
        }
        let mut unsaved = 0;
        let mut filters = 0;
        let mut pending = 0;
        let mut remote = 0;
        let db = self.shelf.store.read();
        for space in &self.spaces {
            let drafts = space.profile.as_ref().map_or(&[][..], |id| db.drafts(id));
            for tab in &space.tabs {
                if tab.pending_filters(cx) {
                    filters += 1;
                }
                if tab.pending.is_some() {
                    pending += 1;
                }
                let current = tab.editor.read(cx).value();
                let retained = failure.is_none()
                    && drafts.iter().any(|r| {
                        r.title == tab.title
                            && r.target == tab.target
                            && r.body == current.as_ref()
                            && r.condition.as_deref() == tab.pending_condition(cx)
                    });
                if ((tab.content_changed(space.engine == 2, cx)
                    || tab.pending_condition(cx).is_some())
                    && !retained)
                    || tab.alternate_changed(space.engine == 2, cx)
                {
                    unsaved += 1;
                }
            }
            remote += space.tasks.outstanding();
        }
        if filters > 0 {
            notes.push(format!(
                "{filters} 个浏览标签有未应用的筛选或排序，退出后会丢失这些修改。"
            ));
        }
        if unsaved > 0 {
            notes.push(format!(
                "{unsaved} 个查询标签未完整保存为草稿。退出后会丢失未保存的修改。"
            ));
        }
        if self
            .spaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .any(|t| t.cells.has_changes())
        {
            notes.push("单元格编辑和草稿仅保留在当前标签页，退出会丢弃这些内容。".into());
        }
        if self.panel.as_ref().is_some_and(Panel::unsent) {
            notes.push("当前管理表单还有未提交的修改。".to_owned());
        }
        if pending > 0 {
            notes.push(format!(
                "退出会断开 {pending} 个查询请求，服务端仍可能继续执行。"
            ));
        }
        if remote > 0 {
            notes.push(format!("{remote} 个后台任务尚未确认结束。退出不会停止服务端任务，本次连接的任务列表将清空。"));
        }
        if notes.is_empty() {
            return true;
        }
        let previous = w.focused(cx);
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        self.exit = Some(ExitPrompt {
            notes,
            focus,
            previous,
            retry: failure.is_some(),
        });
        cx.notify();
        false
    }
    fn cancel_exit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = self.exit.take().and_then(|p| p.previous) {
            old.focus(w, cx)
        }
        cx.notify();
    }
    pub(super) fn exit_prompt(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let dialog = self.exit.as_ref().unwrap();
        div()
            .size_full()
            .font_family("Microsoft YaHei UI")
            .bg(p.surface)
            .text_color(p.ink)
            .text_size(px(14.))
            .track_focus(&dialog.focus)
            .flex()
            .items_center()
            .justify_center()
            .p(px(18.))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                cx.stop_propagation();
                if e.keystroke.key == "escape" {
                    s.cancel_exit(w, cx)
                }
            }))
            .child(
                div()
                    .max_w(px(530.))
                    .w_full()
                    .max_h_full()
                    .id("exit-panel")
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .bg(p.raised)
                    .border_1()
                    .border_color(p.border)
                    .rounded(px(10.))
                    .p(px(21.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(18.))
                            .child("退出 SearchDBPad？"),
                    )
                    .children(
                        dialog
                            .notes
                            .iter()
                            .cloned()
                            .map(|s| div().flex_none().line_height(px(23.)).child(s)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(10.))
                            .pt(px(8.))
                            .child(
                                p.button("exit-discard")
                                    .text_color(p.danger)
                                    .child(if dialog.retry {
                                        "放弃未保存内容并退出"
                                    } else {
                                        "确认退出"
                                    })
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        if s.exit.is_some()
                                            && !s.panel.as_ref().is_some_and(Panel::busy)
                                        {
                                            let _ = s.shelf.store.flush();
                                            w.remove_window();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(div().flex_1())
                            .when(dialog.retry, |d| {
                                d.child(p.button("exit-retry").child("重试保存").on_click(
                                    cx.listener(|s, _, w, cx| {
                                        s.cancel_exit(w, cx);
                                        if s.request_exit(w, cx) {
                                            w.remove_window()
                                        }
                                    }),
                                ))
                            })
                            .child(
                                p.button("exit-back")
                                    .bg(p.soft)
                                    .text_color(p.accent)
                                    .child("返回工作台  Esc")
                                    .on_click(cx.listener(|s, _, w, cx| s.cancel_exit(w, cx))),
                            ),
                    ),
            )
    }
}
