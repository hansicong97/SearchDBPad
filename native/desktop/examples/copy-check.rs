//! Reads only test output from archived migration fixtures. This
//! example has no network entry point and never discovers a user's profile.
use searchdbpad_desktop::{
    Failure,
    store::{History, Library, Outcome, Store, Theme},
};
use std::{env, fs, path::PathBuf};

fn check_library(db: &Library, workbench: bool) {
    assert_eq!(db.theme, Theme::Dark);
    assert_eq!(db.folders.len(), 2);
    assert_eq!(db.profiles.len(), 3);
    let top = db.folders.iter().find(|f| f.name == "测试分组").unwrap();
    let nested = db.folders.iter().find(|f| f.name == "第二层").unwrap();
    assert_eq!(nested.parent.as_ref(), Some(&top.id));
    for (engine, source) in ["east", "west", "books"].into_iter().enumerate() {
        let name = format!("合成连接-{source}");
        let p = db.profiles.iter().find(|p| p.address.name == name).unwrap();
        assert_ne!(p.id, source);
        assert_eq!(p.address.engine, engine);
        assert_eq!(p.address.folder.as_ref(), Some(&nested.id));
        assert_eq!(p.address.username, if engine == 0 { "fixture" } else { "" });
        assert!(!p.remembered() && db.unlock(&p.id).unwrap().is_none());
        assert!(!p.prefs.drafts && p.prefs.history == History::Off);
        let favorites: Vec<_> = db.favorites(&p.id).collect();
        assert_eq!(favorites.len(), 1);
        assert_eq!(favorites[0].text.title, "跨版本收藏");
        assert_eq!(favorites[0].text.body, "{\"size\":7}");
        let drafts = db.drafts(&p.id);
        let history: Vec<_> = db.history(&p.id).collect();
        if !workbench {
            assert!(drafts.is_empty() && history.is_empty());
            continue;
        }
        assert_eq!(drafts.len(), 1);
        assert!(drafts[0].active);
        assert_eq!(history.len(), 1);
        let entry = history[0];
        match engine {
            0 => {
                assert_eq!(drafts[0].body, "{\n  \"北京\":");
                assert_eq!(drafts[0].target, "orders-2026");
                assert_eq!(entry.outcome, Outcome::Success);
                assert_eq!(entry.total, Some(10_000));
                assert!(entry.lower_bound);
                assert_eq!(entry.text.body, "{\"size\":3}");
            }
            1 => {
                let condition = drafts[0].condition.as_ref().unwrap();
                assert_eq!(condition.field, "city");
                assert_eq!(condition.value, "上海");
                assert_eq!(entry.outcome, Outcome::Cancelled);
                assert!(entry.text.body.is_empty());
            }
            _ => {
                let condition = drafts[0].condition.as_ref().unwrap();
                assert_eq!(condition.filters, "city:北京\nprice:[10 TO 20]");
                assert_eq!(entry.outcome, Outcome::Interrupted);
                assert!(entry.text.body.is_empty());
            }
        }
    }
}

fn main() {
    let stage = env::args().nth(1).unwrap();
    assert!(matches!(stage.as_str(), "copy" | "reopen"));
    let run = env::var("SDBP_COPY_TEST").unwrap();
    let token = run.strip_prefix("copy-").unwrap();
    assert!(token.len() == 32 && token.bytes().all(|c| c.is_ascii_hexdigit()));
    let work = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.orca/gpui-rc2")
        .canonicalize()
        .unwrap();
    let base = work.join(&run);
    assert_eq!(base.canonicalize().unwrap(), base);
    assert_eq!(fs::read_to_string(base.join("fixture-id")).unwrap(), run);
    for version in ["v041", "current"] {
        let workbench = version == "current";
        let source = base.join(version);
        assert_eq!(source.canonicalize().unwrap(), source);
        let profile = source.join("native");
        let files = ["connections", "theme", "dsl-favorites", "query-workbench"]
            .iter()
            .take(if workbench { 4 } else { 3 })
            .map(|name| source.join(format!("{name}.json")))
            .collect::<Vec<_>>();
        for file in &files {
            assert_eq!(file.canonicalize().as_ref().unwrap(), file);
        }
        if stage == "copy" {
            fs::create_dir(&profile).unwrap();
        }
        assert_eq!(profile.canonicalize().unwrap(), profile);
        let mut store = Store::open(&profile).unwrap();
        let count = if workbench { 3 } else { 0 };
        if stage == "copy" {
            assert!(store.read().profiles.is_empty());
            assert!(
                store
                    .preview_files(&[files[0].clone(), files[0].clone()])
                    .is_err()
            );
            if workbench {
                assert!(matches!(
                    store.preview_file(&files[3]),
                    Err(Failure::LegacyOwner)
                ));
            }
            let preview = store.preview_files(&files).unwrap();
            assert!(!profile.join("library.secure").exists());
            assert_eq!(preview.counts.profiles, 3);
            assert_eq!(preview.counts.folders, 2);
            assert_eq!(preview.counts.favorites, 1);
            assert_eq!(preview.counts.drafts, count);
            assert_eq!(preview.counts.history, count);
            assert_eq!(preview.counts.reenter, 1);
            let undo = store.copy_preview(preview).unwrap();
            check_library(store.read(), workbench);
            let stale = store.preview_files(&files).unwrap();
            store.undo_copy(&undo).unwrap();
            assert!(store.read().profiles.is_empty());
            assert_eq!(store.read().theme, Theme::System);
            assert!(matches!(store.copy_preview(stale), Err(Failure::Changed)));
            let preview = store.preview_files(&files).unwrap();
            store.copy_preview(preview).unwrap();
        }
        check_library(store.read(), workbench);
        let repeat = store.preview_files(&files).unwrap();
        assert_eq!(repeat.counts.duplicates, 6 + count * 2);
        assert!(repeat.items.is_empty());
        assert!(profile.join("library.secure").is_file());
        println!(
            "PASS {stage} {version} 3 profiles 2 folders 1 favorite 1 theme {count} drafts {count} history"
        );
    }
}
