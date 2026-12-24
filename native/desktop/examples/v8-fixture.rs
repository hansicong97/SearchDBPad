use searchdbpad_desktop::store::*;
fn main() {
    let mut args = std::env::args().skip(1);
    let root = std::path::PathBuf::from(args.next().unwrap());
    let port = args.next().unwrap().parse::<u16>().unwrap();
    assert!(
        root.is_absolute() && !root.exists() && root.file_name().unwrap() == "SearchDBPad.Native"
    );
    std::fs::create_dir(&root).unwrap();
    let mut store = Store::open(&root).unwrap();
    let lib = store.edit();
    lib.theme = if args.next().as_deref() == Some("dark") {
        Theme::Dark
    } else {
        Theme::Light
    };
    for (group, items) in [
        ("开发环境", vec![("订单中心", 0), ("商品检索", 1)]),
        ("测试环境", vec![("日志分析", 0), ("知识库", 2)]),
        ("生产环境", vec![("线上搜索", 0)]),
    ] {
        let folder = lib.save_folder(None, group, None).unwrap();
        for (name, engine) in items {
            let id = lib
                .save_profile(
                    None,
                    Address {
                        name: name.into(),
                        engine,
                        url: format!(
                            "http://127.0.0.1:{port}/{}",
                            if engine == 2 {
                                "solr"
                            } else {
                                match name {
                                    "订单中心" => "",
                                    "商品检索" => "products",
                                    "日志分析" => "logs",
                                    _ => "online",
                                }
                            }
                        ),
                        username: String::new(),
                        folder: Some(folder.clone()),
                    },
                    Credential::Forget,
                )
                .unwrap();
            if name == "订单中心" {
                for (title, body) in [
                    (
                        "失败订单排查",
                        r#"{"query":{"term":{"status":"failed"}},"size":50}"#,
                    ),
                    (
                        "大额订单",
                        r#"{"query":{"range":{"amount":{"gte":1000}}},"size":50}"#,
                    ),
                    (
                        "超时订单",
                        r#"{"query":{"term":{"reason":"timeout"}},"size":50}"#,
                    ),
                ] {
                    lib.favorite(
                        &id,
                        None,
                        Text {
                            title: title.into(),
                            body: body.into(),
                            target: "orders".into(),
                            ..Text::default()
                        },
                    )
                    .unwrap();
                }
            }
        }
    }
    store.flush().unwrap();
}
