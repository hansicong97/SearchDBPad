use searchdbpad_desktop::{Failure, query, store::*};
use serde_json::json;
use std::fs;

fn address(name: &str) -> Address {
    Address {
        name: name.into(),
        url: "http://127.0.0.1:9234".into(),
        username: "fixture".into(),
        ..Default::default()
    }
}
fn tab(input: &str) -> Text {
    Text {
        target: "orders".into(),
        title: "北京".into(),
        body: input.into(),
        active: true,
        ..Text::default()
    }
}
fn profile(lib: &mut Library) -> String {
    lib.save_profile(None, address("fixture"), Credential::Forget)
        .unwrap()
}

#[test]
fn identity_tree_and_scope() {
    let mut db = Library::default();
    let root = db.save_folder(None, "开发", None).unwrap();
    let leaf = db.save_folder(None, "本机", Some(&root)).unwrap();
    assert_eq!(db.breadcrumb(Some(&leaf)), "开发 / 本机");
    assert_eq!(
        db.save_folder(Some(&root), "开发", Some(&leaf)),
        Err(Failure::Invalid)
    );
    assert_eq!(
        db.save_folder(None, "本机", Some(&root)),
        Err(Failure::Duplicate)
    );
    assert_eq!(db.remove_folder(&root), Err(Failure::Changed));
    let mut a = address("a");
    a.folder = Some(leaf.clone());
    let owner = db
        .save_profile(None, a.clone(), Credential::Forget)
        .unwrap();
    assert_eq!(db.remove_folder(&leaf), Err(Failure::Changed));
    a.username = "other".into();
    assert_eq!(
        db.save_profile(Some(&owner), a.clone(), Credential::Keep),
        Err(Failure::Changed)
    );
    a.url = "https://test@example.test".into();
    assert!(db.save_profile(None, a, Credential::Forget).is_err());
    db.remove_profile(&owner).unwrap();
    db.remove_folder(&leaf).unwrap();
    db.remove_folder(&root).unwrap();
}

#[test]
fn recording_is_opt_in_bounded_and_isolated() {
    let mut db = Library::default();
    let a = profile(&mut db);
    let b = db
        .save_profile(None, address("two"), Credential::Forget)
        .unwrap();
    let valid = tab(r#"{"query":{"match_all":{}}}"#);
    assert!(db.start(&a, valid.clone()).is_none());
    assert!(db.save_drafts(&a, vec![valid.clone()]).is_err());
    db.configure(
        &a,
        Preferences {
            history: History::Summary,
            drafts: true,
        },
    )
    .unwrap();
    let id = db.start(&a, valid.clone()).unwrap();
    assert!(db.history(&a).next().unwrap().text.body.is_empty());
    db.finish(
        &id,
        Outcome::Success,
        8,
        Some(HitSummary {
            total: Some(5),
            ..Default::default()
        }),
    );
    db.finish(&id, Outcome::Failed, 9, None);
    assert_eq!(db.history(&a).next().unwrap().total, Some(5));
    db.configure(
        &a,
        Preferences {
            history: History::Full,
            drafts: true,
        },
    )
    .unwrap();
    for s in [
        r#"{"p\u0061ssword":"x"}"#,
        r#"{"api_Key":"x"#,
        "Private-key: value",
        r#"https:\/\/u:p@example.test"#,
        "Authorization",
        "Bearer canary-value",
        "refreshToken",
    ] {
        assert!(sensitive(s), "expected credential pattern");
        assert_eq!(db.favorite(&a, None, tab(s)), Err(Failure::Sensitive));
        db.start(&a, tab(s)).unwrap();
        assert!(db.history(&a).next().unwrap().text.body.is_empty());
    }
    let stats = db
        .save_drafts(&a, vec![valid.clone(), tab("{"), tab("token")])
        .unwrap();
    assert_eq!((stats.saved, stats.omitted), (2, 1));
    assert_eq!(db.drafts(&a)[1].body, "{");
    db.favorite(&a, None, valid.clone()).unwrap();
    for _ in 0..505 {
        db.start(&a, valid.clone()).unwrap();
    }
    assert_eq!(db.history(&a).count(), 500);
    assert_eq!(db.history(&b).count(), 0);
    assert_eq!(db.favorites(&b).count(), 0);
    db.configure(&a, Preferences::default()).unwrap();
    assert_eq!(db.drafts(&a).len(), 2);
    db.remove_profile(&a).unwrap();
    assert!(
        db.drafts(&a).is_empty()
            && db.history(&a).next().is_none()
            && db.favorites(&a).next().is_none()
    );
}

#[test]
fn additive_preview_filters_duplicates_and_can_rollback() {
    let input=json!({
        "folders":[{"id":"sub","name":"次级","parentId":"root"},{"id":"root","name":"开发"}],
        "connections":[{"name":"server","url":"http://localhost:9981","folderId":"sub","authType":"basic","username":"demo","password":"synthetic-canary"}],
        "favorites":[{"name":"orders","indexName":"orders","dsl":"{\"size\":10}"}],
        "theme":"light",
    }).to_string();
    let mut store = Store::volatile();
    let first = store.preview(input.as_bytes()).unwrap();
    assert!(store.read().profiles.is_empty());
    assert_eq!(first.counts.reenter, 1);
    assert!(!first.items.join(" ").contains("synthetic-canary"));
    let undo = store.copy_preview(first).unwrap();
    let second = store.preview(input.as_bytes()).unwrap();
    assert_eq!(second.counts.duplicates, 4);
    assert!(!store.read().profiles[0].remembered());
    assert_eq!(store.read().profiles[0].address.engine, 0);
    assert_eq!(store.read().theme, Theme::Light);
    store.undo_copy(&undo).unwrap();
    assert_eq!(store.read().theme, Theme::System);
    assert!(matches!(store.copy_preview(second), Err(Failure::Changed)));
    assert!(store.read().profiles.is_empty());
    assert!(
        store
            .preview(input.replace("\"sub\"", "\"root\"").as_bytes())
            .is_err()
    );
    assert!(
        store
            .preview(input.replace("basic", "apiKey").as_bytes())
            .is_err()
    );
    assert!(store.read().folders.is_empty());
}

#[test]
fn query_builders_validate_and_page() {
    for op in query::OPERATORS {
        let text = query::simple("price", op, "55").unwrap();
        let page = query::page(&text, false, 1, None).unwrap();
        assert_eq!(query::body(&page).unwrap()["from"], 20);
        assert_eq!(
            query::body(&query::page(&page, false, -1, None).unwrap()).unwrap()["from"],
            0
        );
    }
    let s = query::solr("*:*", "city:北京\r\ncost:34", "id asc", "2", "25").unwrap();
    let b = query::body(&query::page(&s, true, 1, None).unwrap()).unwrap();
    assert_eq!(b["fq"][1], "cost:34");
    assert_eq!(b["start"], 27);
    assert!(query::solr("*:*", "{!a}", "", "0", "1").is_err());
    assert!(query::page(r#"{"search_after":[1]}"#, false, 1, None).is_err());
    assert!(query::sort_by(&s, true, "id desc,other", false).is_err());
}

#[test]
fn comparison_requires_stable_keys() {
    let sample = |ids: Vec<&str>, target: &str| {
        query::Sample::from_response(
            target.into(),
            r#"{"query":{"match_all":{}}}"#.into(),
            &json!({"total":10,"totalRelation":"gte","hits":ids.iter().map(|id|json!({"id":id,"index":"one"})).collect::<Vec<_>>()}),
            false,
        )
    };
    let a = sample(vec!["a", "b", "c"], "orders");
    let b = sample(vec!["b", "a", "d"], "orders");
    let diff = a.compare(&b).unwrap();
    assert_eq!(diff["移入"], json!([["one", "d"]]));
    assert_eq!(diff["移出"], json!([["one", "c"]]));
    assert_eq!(diff["排名变化"].as_array().unwrap().len(), 2);
    assert!(a.compare(&sample(vec!["x"], "other")).is_err());
    assert!(a.compare(&sample(vec!["a", "a"], "orders")).unwrap()["移入"].is_null());
    let mut untracked = b;
    untracked.relation = "untracked".into();
    let diff = a.compare(&untracked).unwrap();
    assert_eq!(diff["A"]["命中"], 10);
    assert!(diff["B"]["命中"].is_null());
    assert_eq!(diff["B"]["精度"], "untracked");
}

#[cfg(windows)]
#[test]
fn protected_atomic_restart_lock_and_wrong_blob() {
    let root = std::env::temp_dir().join(format!("searchdbpad-test-{}", uuid::Uuid::new_v4()));
    let path = root.join("library.secure");
    let secret = "synthetic-secret-canary";
    let mut a = Store::open(&root).unwrap();
    assert!(matches!(Store::open(&root), Err(Failure::Busy)));
    let owner = a
        .edit()
        .save_profile(None, address("first"), Credential::Remember(secret))
        .unwrap();
    a.edit()
        .configure(
            &owner,
            Preferences {
                history: History::Full,
                drafts: true,
            },
        )
        .unwrap();
    let oldest = a.snapshot().unwrap();
    a.edit()
        .start(&owner, tab("synthetic-query-canary"))
        .unwrap();
    a.flush().unwrap();
    oldest.save().unwrap();
    let data = fs::read(&path).unwrap();
    for marker in [secret, "synthetic-query-canary", "127.0.0.1", "first"] {
        assert!(
            !data
                .windows(marker.len())
                .any(|part| part == marker.as_bytes())
        );
    }
    drop(a);
    let mut b = Store::open(&root).unwrap();
    assert_eq!(b.read().unlock(&owner).unwrap().unwrap().as_str(), secret);
    assert_eq!(
        b.read().history(&owner).next().unwrap().outcome,
        Outcome::Interrupted
    );
    assert!(
        b.transaction::<()>(|db| {
            db.remove_profile(&owner)?;
            Err(Failure::Invalid)
        })
        .is_err()
    );
    assert!(b.read().profile(&owner).is_ok());
    b.transaction(|db| db.save_profile(Some(&owner), address("renamed"), Credential::Forget))
        .unwrap();
    drop(b);
    assert!(
        Store::open(&root)
            .unwrap()
            .read()
            .unlock(&owner)
            .unwrap()
            .is_none()
    );
    fs::write(&path, b"malformed").unwrap();
    assert!(matches!(Store::open(&root), Err(Failure::Protection)));
    assert_eq!(fs::read(&path).unwrap(), b"malformed");
    fs::remove_file(path).unwrap();
    fs::remove_file(root.join("library.lock")).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn single_filters_round_trip_without_rounding_or_hidden_clauses() {
    for (raw, expected) in [
        (" 123 ", json!(123)),
        ("00123", json!("00123")),
        ("-05.5", json!("-05.5")),
        ("5e6", json!("5e6")),
        ("9007199254740993", json!("9007199254740993")),
        ("0.10000000000000001", json!("0.10000000000000001")),
        ("null", json!(null)),
        ("false", json!(false)),
        (r#""false""#, json!("false")),
        (r#""  北京  ""#, json!("  北京  ")),
    ] {
        let q = query::body(&query::simple("k", "term", raw).unwrap()).unwrap();
        assert_eq!(q["query"]["term"]["k"], expected);
        let f = query::simple_filter(&q).unwrap();
        let restored = query::simple(&f.field, query::OPERATORS[f.operator], &f.value).unwrap();
        assert_eq!(query::body(&restored).unwrap(), q);
    }
    for (index, op) in query::OPERATORS.iter().enumerate() {
        let q = query::body(&query::simple("k", op, "55").unwrap()).unwrap();
        let f = query::simple_filter(&q).unwrap();
        assert_eq!(index, f.operator);
    }
    for condition in [
        json!({"term":{"k":{"value":"a"}}}),
        json!({"term":{"k":5,"j":6}}),
        json!({"range":{"k":{"gte":42,"lt":100}}}),
        json!({"bool":{"filter":[{"term":{"k":5}}]}}),
        json!({"match":{"k":2}}),
    ] {
        assert!(query::simple_filter(&json!({"query":condition})).is_none());
    }
}

#[test]
fn legacy_window_preferences_default_and_geometry_is_bounded() {
    use searchdbpad_desktop::store::{Geometry, Library};
    let mut v = serde_json::to_value(Library::default()).unwrap();
    v.as_object_mut().unwrap().remove("geometry");
    let loaded: Library = serde_json::from_value(v).unwrap();
    assert_eq!(loaded.geometry, Geometry::default());
    let g = Geometry {
        left: 1,
        right: u16::MAX,
        split: 1000,
        hide_right: true,
        ..Default::default()
    }
    .normalized();
    assert_eq!(
        (g.left, g.right, g.split, g.hide_right),
        (184, 380, 760, true)
    );
}

#[test]
#[cfg(windows)]
fn protected_backup_is_additive_credential_free_bounded_and_reversible() {
    let root = std::env::temp_dir().join(format!("sdbp-archive-{}", uuid::Uuid::new_v4()));
    let mut a = Store::open(&root.join("source")).unwrap();
    let folder = a.edit().save_folder(None, "北京", None).unwrap();
    let mut server = address("recovery-only");
    server.folder = Some(folder);
    let marker = uuid::Uuid::new_v4().to_string();
    let owner = a
        .edit()
        .save_profile(None, server, Credential::Remember(&marker))
        .unwrap();
    a.edit()
        .configure(
            &owner,
            Preferences {
                drafts: true,
                history: History::Full,
            },
        )
        .unwrap();
    a.edit().display = DisplaySettings {
        density: 2,
        types: false,
        page: 100,
        icons: true,
        solr_count: Some(10_000),
    };
    a.edit().geometry.left = 295;
    a.edit().theme = Theme::Dark;
    let sample = tab(r#"{"query":{"term":{"city":"北京"}}}"#);
    a.edit().save_drafts(&owner, vec![sample.clone()]).unwrap();
    a.edit().start(&owner, sample.clone()).unwrap();
    a.edit().favorite(&owner, None, sample.clone()).unwrap();
    a.flush().unwrap();
    let meta = root.join("metadata.sdbpad");
    let full = root.join("history.sdbpad");
    let invalid = root.join("broken.sdbpad");
    let snapshot = a.snapshot().unwrap();
    let short = snapshot.backup_to(&meta, false).unwrap();
    let long = snapshot.backup_to(&full, true).unwrap();
    assert_eq!((short.history, short.drafts, short.reenter), (0, 0, 1));
    assert_eq!((long.history, long.drafts, long.reenter), (1, 1, 1));
    assert_eq!(
        snapshot.backup_to(&full, false).unwrap_err(),
        Failure::Destination
    );
    assert_eq!(
        snapshot
            .backup_to(&root.join("file.json"), false)
            .unwrap_err(),
        Failure::Format
    );
    let bytes = fs::read(&full).unwrap();
    for word in [&*marker, "北京", "recovery-only", "127.0.0.1", "fixture"] {
        assert!(!bytes.windows(word.len()).any(|w| w == word.as_bytes()));
    }
    let mut b = Store::open(&root.join("target")).unwrap();
    fs::write(&invalid, &bytes[..bytes.len() - 1]).unwrap();
    assert!(b.preview_file(&invalid).is_err());
    assert!(b.read().profiles.is_empty());
    let plan = b.snapshot().unwrap().preview_file(&meta).unwrap();
    let before = b.preview_file(&full).unwrap();
    let undo = b.copy_preview(plan).unwrap();
    assert_eq!(b.read().profiles.len(), 1);
    assert!(b.read().drafts(&b.read().profiles[0].id).is_empty());
    assert!(matches!(b.copy_preview(before), Err(Failure::Changed)));
    b.undo_copy(&undo).unwrap();
    assert!(b.read().profiles.is_empty());
    assert_eq!(b.read().geometry, Geometry::default());
    let plan = b.preview_file(&full).unwrap();
    assert_eq!(plan.counts, long);
    b.copy_preview(plan).unwrap();
    drop(b);
    let mut b = Store::open(&root.join("target")).unwrap();
    assert_eq!(b.read().profiles.len(), 1);
    let restored = b.read().profiles[0].id.clone();
    assert_ne!(restored, owner);
    assert!(b.read().unlock(&restored).unwrap().is_none());
    assert!(a.read().unlock(&owner).unwrap().is_some());
    assert_eq!(b.read().drafts(&restored)[0].body, sample.body);
    assert_eq!(
        b.read().history(&restored).next().unwrap().outcome,
        Outcome::Interrupted
    );
    assert_eq!(b.read().favorites(&restored).count(), 1);
    assert_eq!(b.read().theme, Theme::Dark);
    assert_eq!(b.read().geometry.left, 295);
    assert_eq!(b.read().display, a.read().display);
    b.edit().display = DisplaySettings::default();
    b.edit().clear_history(&restored, None);
    let dup = b.preview_file(&full).unwrap();
    assert!(dup.items.is_empty());
    assert_eq!(dup.counts.duplicates, 5);
    assert!(!dup.changes_appearance());
    assert_eq!(b.read().display, DisplaySettings::default());
    assert!(b.read().history(&restored).next().is_none());
    let mut c = Store::volatile();
    let group = c.edit().save_folder(None, "北京", None).unwrap();
    let mut local = address("recovery-only");
    local.folder = Some(group);
    local.username = "other".into();
    c.edit()
        .save_profile(None, local, Credential::Forget)
        .unwrap();
    assert!(matches!(c.preview_file(&full), Err(Failure::Duplicate)));
    assert_eq!(c.read().profiles[0].address.username, "other");
    drop(snapshot);
    drop(a);
    drop(b);
    for path in [full, invalid, meta] {
        fs::remove_file(path).unwrap();
    }
    for name in ["source", "target"] {
        for file in ["library.lock", "library.secure"] {
            fs::remove_file(root.join(name).join(file)).unwrap();
        }
        fs::remove_dir(root.join(name)).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

#[test]
#[cfg(windows)]
fn display_only_recovery_is_reviewed_durable_and_atomic() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = std::env::temp_dir().join(format!("sdbp-preferences-{}", uuid::Uuid::new_v4()));
    let backup = root.join("settings.sdbpad");
    let source = Store::open(&root.join("source")).unwrap();
    source
        .snapshot()
        .unwrap()
        .backup_to(&backup, false)
        .unwrap();
    drop(source);
    let local = DisplaySettings {
        page: 20,
        ..Default::default()
    };
    for name in ["restart", "undo", "blocked"] {
        let folder = root.join(name);
        let mut db = Store::open(&folder).unwrap();
        db.edit().display = local;
        db.flush().unwrap();
        let stale = db.preview_file(&backup).unwrap();
        db.edit().display = local;
        assert!(matches!(db.copy_preview(stale), Err(Failure::Changed)));
        let plan = db.preview_file(&backup).unwrap();
        assert!(plan.changes_appearance());
        assert_eq!(plan.items, ["默认每页条数  20 → 50"]);
        assert_eq!(db.read().display, local);
        let revision = db.revision();
        if name == "blocked" {
            let lock = fs::File::options()
                .read(true)
                .share_mode(0)
                .open(folder.join("library.secure"))
                .unwrap();
            assert!(db.copy_preview(plan).is_err());
            assert_eq!(db.revision(), revision);
            drop(lock);
        } else {
            let undo = db.copy_preview(plan).unwrap();
            assert!(db.can_undo(&undo));
            assert_eq!(db.read().display, DisplaySettings::default());
            assert!(db.preview_file(&backup).unwrap().items.is_empty());
            if name == "undo" {
                db.undo_copy(&undo).unwrap();
            }
        }
        let expected = if name == "restart" {
            DisplaySettings::default()
        } else {
            local
        };
        assert_eq!(db.read().display, expected);
        drop(db);
        let reopened = Store::open(&folder).unwrap();
        assert_eq!(reopened.read().display, expected);
        drop(reopened);
        for file in ["library.secure", "library.lock"] {
            fs::remove_file(folder.join(file)).unwrap();
        }
        fs::remove_dir(folder).unwrap();
    }
    fs::remove_file(root.join("source/library.lock")).unwrap();
    fs::remove_dir(root.join("source")).unwrap();
    fs::remove_file(backup).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn condition_drafts_are_isolated_from_history_and_favorites() {
    let mut db = Library::default();
    let a = profile(&mut db);
    db.configure(
        &a,
        Preferences {
            history: History::Full,
            drafts: true,
        },
    )
    .unwrap();
    let mut text = tab(r#"{"query":{"match_all":{}}}"#);
    text.from_form = true;
    text.condition = Some(Box::new(Condition {
        field: "city".into(),
        operator: 0,
        value: "北京".into(),
        count: "20".into(),
        ..Condition::default()
    }));
    assert_eq!(db.save_drafts(&a, vec![text.clone()]).unwrap().saved, 1);
    assert_eq!(db.drafts(&a)[0].condition.as_ref().unwrap().value, "北京");
    assert!(db.drafts(&a)[0].from_form);
    db.start(&a, text.clone()).unwrap();
    db.favorite(&a, None, text.clone()).unwrap();
    assert!(db.history(&a).next().unwrap().text.condition.is_none());
    assert!(db.favorites(&a).next().unwrap().text.condition.is_none());
    text.condition.as_mut().unwrap().operator = query::OPERATORS.len();
    assert_eq!(db.save_drafts(&a, vec![text.clone()]).unwrap().omitted, 1);
    let draft = text.condition.as_mut().unwrap();
    draft.operator = 0;
    draft.filters = "access_token:canary".into();
    assert_eq!(db.save_drafts(&a, vec![text]).unwrap().omitted, 1);
    assert!(!serde_json::to_string(&db).unwrap().contains("canary"));
    let old: Text =
        serde_json::from_str(r#"{"title":"a","target":"b","body":"{}","active":true}"#).unwrap();
    assert!(!old.from_form && old.condition.is_none());
}

#[test]
fn history_selection_and_totals_do_not_expand_on_commit() {
    let mut db = Library::default();
    let a = profile(&mut db);
    let b = db
        .save_profile(None, address("two"), Credential::Forget)
        .unwrap();
    for owner in [&a, &b] {
        db.configure(
            owner,
            Preferences {
                drafts: false,
                history: History::Summary,
            },
        )
        .unwrap();
    }
    let mut text = tab("{}");
    text.from_form = true;
    let first = db.start(&a, text.clone()).unwrap();
    let not_selected = db.start(&a, tab("{}")).unwrap();
    let other = db.start(&b, text.clone()).unwrap();
    let row = db.history(&a).find(|e| e.id == first).unwrap();
    assert!(row.text.from_form && row.text.body.is_empty());
    let confirmed = vec![first.clone(), first.clone(), other.clone()];
    let late = db.start(&a, text).unwrap();
    db.finish(
        &late,
        Outcome::Success,
        11,
        Some(HitSummary {
            total: Some(10000),
            lower_bound: true,
            server_ms: Some(3),
        }),
    );
    assert_eq!(db.remove_history(&a, &confirmed).unwrap(), 1);
    assert_eq!(db.remove_history(&a, &confirmed).unwrap(), 0);
    assert_eq!(db.remove_history(&a, &[]), Err(Failure::Invalid));
    let rows: Vec<_> = db.history(&a).collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, late);
    assert_eq!(rows[0].hit_label(), "命中 ≥ 10000");
    let mut row = rows[0].clone();
    row.total = Some(0);
    assert_eq!(row.hit_label(), "总数不确定");
    row.lower_bound = false;
    assert_eq!(row.hit_label(), "命中 0");
    row.total = None;
    assert!(row.hit_label().is_empty());
    assert_eq!(rows[0].server_ms, Some(3));
    assert_eq!(rows[1].id, not_selected);
    assert_eq!(db.history(&b).next().unwrap().id, other);
}

#[test]
fn anonymous_http_metadata_is_portable_but_approval_and_credentials_are_not() {
    let mut lib = Library::default();
    let mut a = address("remote fixture");
    a.username.clear();
    a.url = "http://example.invalid:9200/cluster".into();
    let owner = lib
        .save_profile(None, a.clone(), Credential::Forget)
        .unwrap();
    let saved = lib.profile(&owner).unwrap();
    assert!(saved.address.needs_http_consent());
    assert!(!saved.remembered());
    assert!(lib.unlock(&owner).unwrap().is_none());
    a.name = "metadata only".into();
    a.username = "synthetic".into();
    assert_eq!(
        lib.save_profile(None, a.clone(), Credential::Remember("never-store")),
        Err(Failure::Invalid)
    );
    let imported = lib.save_profile(None, a, Credential::Forget).unwrap();
    assert!(!lib.profile(&imported).unwrap().remembered());
    assert!(lib.unlock(&imported).unwrap().is_none());
}

#[test]
fn appearance_survives_round_trip_and_old_libraries() {
    let mut db = Library::default();
    let owner = profile(&mut db);
    db.theme = Theme::Dark;
    db.display = DisplaySettings {
        density: 2,
        types: false,
        page: 100,
        icons: true,
        solr_count: Some(DisplaySettings::EXACT),
    };
    let mut raw = json!(db);
    let read =
        |value: &serde_json::Value| serde_json::from_value::<Library>(value.clone()).unwrap();
    assert_eq!(read(&raw).display, db.display);
    raw.as_object_mut().unwrap().remove("display");
    assert_eq!(read(&raw).display, DisplaySettings::default());
    assert_eq!(read(&raw).theme, Theme::Dark);
    raw.as_object_mut().unwrap().remove("theme");
    assert_eq!(read(&raw).theme, Theme::System);
    raw["theme"] = json!("unknown");
    raw["display"] = json!({"density": 3, "types": false, "icons": "true", "page": -1});
    let recovered = read(&raw);
    assert!(recovered.profile(&owner).is_ok());
    assert_eq!(recovered.theme, Theme::System);
    assert_eq!(
        recovered.display,
        DisplaySettings {
            types: false,
            ..Default::default()
        }
    );
    raw["display"] = json!({"density": 0, "page": 20});
    assert_eq!(
        read(&raw).display,
        DisplaySettings {
            density: 0,
            page: 20,
            ..Default::default()
        }
    );
    raw["display"] = json!(null);
    assert_eq!(read(&raw).display, DisplaySettings::default());
    for invalid in [
        json!(0),
        json!(-1),
        json!("42"),
        json!(2147483648_u64),
        json!(1.5),
    ] {
        raw["display"] = json!({"page":100, "solr_count":invalid});
        let d = read(&raw).display;
        assert_eq!((d.page, d.solr_count), (100, None));
    }
}

#[test]
fn only_verified_solr_nine_browses_inherit_a_valid_count_preference() {
    for invalid in [
        "",
        "0",
        "+1",
        "1.0",
        "12e3",
        " 12",
        "2147483647",
        "2147483648",
        "-2",
    ] {
        assert_eq!(DisplaySettings::threshold(invalid), None);
    }
    for valid in [1, 10_000, 2147483646] {
        let value = DisplaySettings::threshold(&valid.to_string());
        assert_eq!(value, Some(valid));
        let d = DisplaySettings {
            solr_count: value,
            ..Default::default()
        };
        assert_eq!(d.browse_count(true, "9.8.0"), value);
        for version in ["", "9", "8.11.3", "10.0.0", "unknown"] {
            assert_eq!(d.browse_count(true, version), None);
        }
        assert_eq!(d.browse_count(false, "9.1.2"), None);
    }
}
