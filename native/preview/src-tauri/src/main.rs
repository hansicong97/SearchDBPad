#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use searchdbpad_transport::{Reply, Session};
use std::io::Read;
use tauri::{
    menu::{MenuBuilder, SubmenuBuilder},
    webview::NewWindowResponse,
    Emitter, State, WebviewWindowBuilder,
};

#[tauri::command]
async fn connect(session: State<'_, Session>, input: String) -> Reply {
    session.connect(&input).await
}

#[tauri::command]
async fn resources(session: State<'_, Session>, connection_id: String) -> Reply {
    session.resources(&connection_id).await
}

#[tauri::command]
async fn schema(session: State<'_, Session>, connection_id: String, resource: String) -> Reply {
    session.schema(&connection_id, &resource).await
}

#[tauri::command]
async fn query(session: State<'_, Session>, message: String) -> Reply {
    session.query(&message).await
}

#[tauri::command]
fn cancel(session: State<'_, Session>, message: String) -> Reply {
    session.cancel(&message)
}

const MAX_FILE: u64 = 256 * 1024;

fn read_query(reader: impl Read) -> Option<String> {
    let mut text = String::new();
    reader.take(MAX_FILE + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > MAX_FILE {
        return None;
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    // Validate structure without normalizing numeric tokens or whitespace.
    if !serde_json::from_str::<serde_json::Value>(text)
        .ok()?
        .is_object()
    {
        return None;
    }
    Some(text.to_owned())
}

// A path can only come from the OS picker, never from the webview.
fn open_query(app: &tauri::AppHandle) {
    let Some(path) = rfd::FileDialog::new()
        .set_title("打开查询文本（不会自动运行）")
        .add_filter("JSON", &["json"])
        .pick_file()
    else {
        return;
    };
    let text = path
        .extension()
        .filter(|ext| ext.eq_ignore_ascii_case("json"))
        .and_then(|_| std::fs::File::open(&path).ok())
        .filter(|file| {
            file.metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE)
        })
        .and_then(read_query);
    let _ = app.emit_to("main", "open-query", text);
}

fn app() -> tauri::Result<()> {
    tauri::Builder::default()
        .manage(Session::default())
        .invoke_handler(tauri::generate_handler![
            connect, resources, schema, query, cancel
        ])
        .setup(|app| {
            let file = SubmenuBuilder::new(app, "文件")
                .text("open", "打开查询…")
                .text("settings", "设置…")
                .separator()
                .text("exit", "退出")
                .build()?;
            let menu = MenuBuilder::new(app).item(&file).build()?;
            WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?
                .menu(menu)
                .incognito(true)
                .on_navigation(|url| url.origin().ascii_serialization() == "http://tauri.localhost")
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_download(|_, _| false)
                .build()?;
            Ok(())
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "settings" => {
                let _ = app.emit_to("main", "settings", ());
            }
            "open" => open_query(app),
            "exit" => app.exit(0),
            _ => (),
        })
        .run(tauri::generate_context!())
}

fn main() {
    let error = if tauri::webview_version().is_err() {
        "未找到 WebView2。请安装 Microsoft Edge WebView2 Evergreen Runtime (x64) 后重试。"
    } else if app().is_err() {
        "预览窗口启动失败。请检查 WebView2 运行时和本地配置目录的访问权限。"
    } else {
        return;
    };
    rfd::MessageDialog::new()
        .set_title("SearchDBPad Native Preview")
        .set_description(error)
        .set_level(rfd::MessageLevel::Error)
        .show();
    std::process::exit(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_source_and_strips_bom() {
        let text = "{\r\n\t\"x\":9007199254740993\r\n}";
        assert_eq!(
            read_query(format!("\u{feff}{text}").as_bytes()).as_deref(),
            Some(text)
        );
    }
    #[test]
    fn rejects_invalid_or_large_input() {
        assert!(read_query(b"[]".as_slice()).is_none());
        assert!(read_query(b"{".as_slice()).is_none());
        assert!(read_query([255u8].as_slice()).is_none());
        let large = "{}".to_owned() + &" ".repeat(MAX_FILE as usize);
        assert!(read_query(large.as_bytes()).is_none());
    }
}
