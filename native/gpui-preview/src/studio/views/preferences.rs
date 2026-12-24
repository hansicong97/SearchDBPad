use super::*;

impl Workbench {
    pub(super) fn preferences_page(&self, p: Palette, cx: &Context<Self>) -> Div {
        let db = self.shelf.store.read();
        let profile = self.owner(cx).and_then(|id| db.profile(id).ok());
        let description = match profile {
            Some(profile) => format!(
                "当前连接  ·  草稿{}    历史{}",
                if profile.prefs.drafts {
                    "自动保存"
                } else {
                    "关闭"
                },
                match profile.prefs.history {
                    History::Off => "关闭",
                    History::Summary => "仅摘要",
                    History::Full => "保存查询正文",
                }
            ),
            None => "临时连接不记录草稿和历史。保存连接后可分别开启。".to_owned(),
        };
        let status = if !self.shelf.warning.is_empty() {
            self.shelf.warning.clone()
        } else {
            "由当前 Windows 账户保护。连接时不会自动运行已保存的查询。".to_owned()
        };

        let mut appearance = wrap();
        for (n, title) in ["跟随系统", "浅色", "深色"].into_iter().enumerate() {
            appearance = appearance.child(
                option(("appearance", n), title, n == self.layout.theme, p)
                    .on_click(cx.listener(move |s, _, w, cx| s.theme(n, w, cx))),
            );
        }
        let mut keys = card(p).child(heading("键盘快捷键"));
        for (shortcut, operation) in [
            ("Ctrl + Enter", "运行查询"),
            ("Ctrl + L  /  Enter", "选中地址或目标  /  打开输入的目标"),
            ("Esc  /  Ctrl + .", "停止查询"),
            ("Ctrl + Shift + F", "格式化查询"),
            ("Alt + F  /  Alt + Q", "筛选字段  /  条件查询"),
            ("Ctrl + T  /  Ctrl + W", "新建  /  关闭查询标签"),
            ("Ctrl + Tab  /  Ctrl + Shift + Tab", "下一个  /  上一个查询"),
            ("Ctrl + N  /  Ctrl + K", "新建连接  /  打开连接库"),
            ("Ctrl + Page Up  /  Page Down", "切换连接"),
            ("Ctrl + S  /  Alt + M", "收藏与历史  /  服务与资源"),
            ("F1  /  Ctrl + ,", "设置与帮助"),
        ] {
            keys = keys.child(
                line()
                    .child(div().flex_1().min_w_0().child(operation))
                    .child(div().text_size(px(12.)).text_color(p.muted).child(shortcut)),
            );
        }
        stack().child(card(p)
            .child(heading("工作台外观"))
            .child(appearance)
            .child(muted("拖动分隔线调整宽度和高度，双击可单独还原。下次打开会保留工作台布局，连接表单始终可见。",p))
            .child(wrap()
                .child(action("layout-reset","恢复默认分栏",p).on_click(cx.listener(|s,_,_,cx| {
                    s.reset_layout(cx);
                    s.panel_mut().message("已恢复默认分栏",false);
                })))
                .child(muted(format!("资源栏 {:.0}   ·   字段栏 {:.0}   ·   编辑区 {:.0}%",self.layout.left,self.layout.right,self.layout.split*100.),p))))
            .child(card(p)
                .child(heading("本机数据"))
                .child(muted(status,p).when(!self.shelf.warning.is_empty(),|v|v.text_color(p.danger)))
                .child(description)
                .child(wrap()
                    .child(action("preferences-records","草稿与历史设置",p)
                        .on_click(cx.listener(|s,_,w,cx|s.open_panel(Records,w,cx))))
                    .child(action("preferences-copy","配置副本",p)
                        .on_click(cx.listener(|s,_,w,cx|s.open_panel(Backup,w,cx))))))
            .child(keys)
            .child(card(p)
                .child(heading(format!("SearchDBPad Native   {}",env!("CARGO_PKG_VERSION"))))
                .child(muted(format!("{}  ·  {}  ·  Rust / GPUI",std::env::consts::OS,std::env::consts::ARCH),p))
                .child(muted("支持 Elasticsearch 6–9、OpenSearch 1–2 和 Solr 8–9。默认只读，切换连接后需重新授权写入。停止本地请求后，请核查服务端任务或已提交的记录。",p)))
    }
}
