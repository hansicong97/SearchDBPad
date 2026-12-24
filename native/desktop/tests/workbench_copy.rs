//! Fresh stores and test-only metadata. Never discover Electron profiles.
use searchdbpad_desktop::{
    Failure,
    store::{History, Outcome, Store, Theme},
};
use serde_json::{Value, json};
use std::fs;

fn connections() -> Value {
    json!({"connections":[
        {"id":"east","name":"东区","url":"http://127.0.0.1:9201","authType":"basic","username":"example"},
        {"id":"west","name":"西区","url":"http://127.0.0.1:8983/solr","authType":"none","engineType":"solr"}
    ]})
}
fn workbench() -> Value {
    json!({
        "schemaVersion":2,
        "preferences":[{"connectionId":"east","persistDrafts":true,"history":"full"}],
        "drafts":[
            {"schemaVersion":2,"id":"two","connectionId":"east","title":"标题","kind":"dsl","dsl":"{\"size\":2}","resourceName":"items","queryLanguage":"elasticsearch-dsl","position":1,"active":false},
            {"schemaVersion":2,"id":"one","connectionId":"east","title":"未完成","kind":"dsl","dsl":"{\n","targetName":"items-2026","resourceName":"items","queryLanguage":"elasticsearch-dsl","position":0,"active":true},
            {"schemaVersion":2,"id":"form","connectionId":"east","title":"筛选","kind":"simple","form":{"field":"value","operator":"lte","value":""},"resourceName":"items","queryLanguage":"elasticsearch-dsl","position":0,"active":true},
            {"schemaVersion":2,"id":"three","connectionId":"west","title":"其他","kind":"solr","form":{"q":"*:*","fq":["city:北京"],"sort":"id asc","start":"2","rows":"3"},"resourceName":"books","queryLanguage":"solr","position":0,"active":true}
        ],
        "history":[
            {"schemaVersion":2,"id":"a","connectionId":"east","resourceName":"items","source":"dsl","queryLanguage":"elasticsearch-dsl",
              "startedAt":"2026-12-10T05:00:00.120+08:00","status":"success","clientDurationMs":8,"serverTook":5,
              "total":10000,"totalRelation":"gte","query":{"size":4},"dsl":"{\n  \"size\":4\n}"},
            {"schemaVersion":2,"id":"b","connectionId":"west","resourceName":"books","source":"simple","queryLanguage":"solr",
              "startedAt":"2026-12-10T05:00:00Z","status":"running","queryOmitted":true,"query":{},"dsl":"cannot copy this text"}
        ]
    })
}

#[test]
fn explicit_sources_only_ordered_incomplete_and_reversible() {
    let root = std::env::temp_dir().join(format!("sdbp-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    let inputs = [
        workbench(),
        json!({"state":{"mode":"dark"},"version":1}),
        connections(),
        json!({"favorites":[{"name":"演示","indexName":"items","dsl":"{\"size\":10}"}]}),
    ];
    let files: Vec<_> = inputs
        .iter()
        .enumerate()
        .map(|(n, v)| {
            let path = root.join(format!("copy-{n}.json"));
            fs::write(&path, v.to_string()).unwrap();
            path
        })
        .collect();
    let mut store = Store::volatile();
    assert!(matches!(
        store.preview_file(&files[0]),
        Err(Failure::LegacyOwner)
    ));
    assert!(
        store
            .preview_files(&[files[0].clone(), files[0].clone()])
            .is_err()
    );
    assert!(store.preview_files(&[]).is_err());
    let preview = store.preview_files(&files).unwrap();
    assert_eq!(preview.counts.history, 2);
    assert_eq!(preview.counts.drafts, 4);
    assert_eq!(preview.counts.reenter, 1);
    assert!(store.read().profiles.is_empty());
    let undo = store.copy_preview(preview).unwrap();
    let current = store.read();
    assert_eq!(current.theme, Theme::Dark);
    assert_eq!(current.favorites("").count(), 1);
    assert!(
        current
            .profiles
            .iter()
            .all(|p| !p.remembered() && !p.prefs.drafts && p.prefs.history == History::Off)
    );
    let east = &current
        .profiles
        .iter()
        .find(|p| p.address.name == "东区")
        .unwrap()
        .id;
    let west = &current
        .profiles
        .iter()
        .find(|p| p.address.name == "西区")
        .unwrap()
        .id;
    let tabs = current.drafts(east);
    assert_eq!(tabs.len(), 3);
    assert_eq!(tabs[0].body, "{\n");
    assert_eq!(tabs[0].target, "items-2026");
    assert_eq!(tabs.iter().filter(|t| t.active).count(), 1);
    assert!(tabs[2].body.is_empty() && tabs[2].condition.is_some());
    assert_eq!(tabs[2].condition.as_ref().unwrap().operator, 5);
    let history = current.history(east).next().unwrap();
    assert_eq!(history.when(), "2026-12-09 21:00:00 UTC");
    assert_eq!(history.text.body, "{\n  \"size\":4\n}");
    assert_eq!(history.hit_label(), "命中 ≥ 10000");
    let solr = &current.drafts(west)[0];
    assert_eq!(solr.condition.as_ref().unwrap().filters, "city:北京");
    assert_eq!(
        serde_json::from_str::<Value>(&solr.body).unwrap()["rows"],
        3
    );
    let interrupted = current.history(west).next().unwrap();
    assert_eq!(interrupted.outcome, Outcome::Interrupted);
    assert!(interrupted.text.body.is_empty());
    let again = store.preview_files(&files).unwrap();
    assert!(again.items.is_empty());
    assert_eq!(again.counts.duplicates, 9);
    store.undo_copy(&undo).unwrap();
    assert!(store.read().profiles.is_empty());
    assert_eq!(store.read().theme, Theme::System);
    assert!(matches!(store.copy_preview(again), Err(Failure::Changed)));
    for (path, input) in files.iter().zip(inputs) {
        assert_eq!(fs::read_to_string(path).unwrap(), input.to_string());
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

#[test]
fn rejects_unknown_mixed_or_sensitive_sources_without_partial_import() {
    let store = Store::volatile();
    for (field, bad) in [
        ("/schemaVersion", json!(3)),
        ("/history/0/queryLanguage", json!("solr")),
        ("/history/0/startedAt", json!("not a date")),
        ("/history/0/query", json!({"token":123})),
        ("/history/0/connectionId", json!("missing")),
        ("/drafts/0/dsl", json!(r#"{"apiKey":"fixture"}"#)),
        ("/drafts/0/id", json!("form")),
        ("/drafts/2/form/operator", json!("unsupported")),
        ("/drafts/3/form/fq", json!(["a\nb"])),
        ("/connections/1/id", json!("east")),
    ] {
        let mut input = workbench();
        input["connections"] = connections()["connections"].take();
        *input.pointer_mut(field).unwrap() = bad;
        assert!(
            store.preview(input.to_string().as_bytes()).is_err(),
            "{field}"
        );
        assert!(store.read().profiles.is_empty());
    }
}
