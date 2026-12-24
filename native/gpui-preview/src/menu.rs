//! Menu items use the same guarded entry points as toolbar buttons.
//! GPUI's Windows menu bar dispatches to the previously focused editor.
use super::*;
use gpui_component::GlobalState;

actions!(
    searchdbpad,
    [
        NewQuery,
        NewConnection,
        SavedConnections,
        ShowSettings,
        QueryLibrary,
        CloseQuery,
        ExitWindow
    ]
);

pub(super) fn install(cx: &mut App) {
    cx.set_menus([Menu::new("文件").items([
        MenuItem::action("新建查询", NewQuery),
        MenuItem::action("新建连接", NewConnection),
        MenuItem::action("打开连接库", SavedConnections),
        MenuItem::action("收藏与历史", QueryLibrary),
        MenuItem::Separator,
        MenuItem::action("设置", ShowSettings),
        MenuItem::Separator,
        MenuItem::action("关闭当前查询", CloseQuery),
        MenuItem::action("退出", ExitWindow),
    ])]);
    let items = cx.get_menus().unwrap_or_default();
    GlobalState::global_mut(cx).set_app_menus(items);
}

impl Workbench {
    pub(super) fn menu_bar(&self) -> Stateful<Div> {
        let bar = div()
            .id("file-menu")
            .w(px(48.))
            .h(px(32.))
            .flex_none()
            .child(self.file_menu.clone());
        #[cfg(feature = "probe")]
        let bar = studio::driver::mark(bar, &"file-menu".into());
        bar
    }
    pub(super) fn menu_events(&self, root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|s, _: &NewQuery, w, cx| s.add_tab(w, cx)))
            .on_action(cx.listener(|s, _: &NewConnection, w, cx| s.new_form(w, cx)))
            .on_action(
                cx.listener(|s, _: &SavedConnections, w, cx| s.open_panel(Page::Library, w, cx)),
            )
            .on_action(cx.listener(|s, _: &QueryLibrary, w, cx| s.open_panel(Page::Records, w, cx)))
            .on_action(
                cx.listener(|s, _: &ShowSettings, w, cx| s.open_panel(Page::Preferences, w, cx)),
            )
            .on_action(cx.listener(|s, _: &CloseQuery, w, cx| {
                if s.home {
                    s.close_home(w, cx)
                } else {
                    s.request_close(s.tab().id, w, cx)
                }
            }))
            .on_action(cx.listener(|s, _: &ExitWindow, w, cx| {
                if s.request_exit(w, cx) {
                    w.remove_window()
                }
            }))
    }
}
