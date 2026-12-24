use searchdbpad_desktop::{Failure, store::*};

fn profile(db: &mut Library, name: &str) -> String {
    let id = db
        .save_profile(
            None,
            Address {
                name: name.into(),
                url: "http://127.0.0.1:28111".into(),
                ..Default::default()
            },
            Credential::Forget,
        )
        .unwrap();
    db.configure(
        &id,
        Preferences {
            drafts: true,
            history: History::Summary,
        },
    )
    .unwrap();
    id
}
fn tab(body: &str) -> Text {
    Text {
        title: "保留我的工作".into(),
        target: "orders".into(),
        body: body.into(),
        active: true,
        ..Text::default()
    }
}
fn filled(count: usize) -> Vec<Text> {
    (0..count)
        .map(|i| Text {
            active: i == 0,
            ..tab(&format!("query {i}"))
        })
        .collect()
}

#[test]
fn a_paused_library_cannot_overwrite_saved_drafts_with_an_empty_session() {
    let mut db = Library::default();
    let a = profile(&mut db, "paused");
    let old = tab("{\n  \"北京\":");
    db.save_drafts(&a, vec![old.clone()]).unwrap();
    db.configure(&a, Preferences::default()).unwrap();
    let automatic = Preferences {
        drafts: true,
        ..Default::default()
    };
    if db.configure(&a, automatic).is_ok() {
        db.save_drafts(&a, vec![tab("{}")]).unwrap();
    }
    assert!(
        db.drafts(&a) == [old],
        "A paused draft was replaced without review"
    );
    assert!(!db.profile(&a).unwrap().prefs.drafts);
}

#[test]
fn a_full_library_never_discards_another_profile_during_autosave() {
    let mut db = Library::default();
    let first = profile(&mut db, "first");
    let second = profile(&mut db, "second");
    db.save_drafts(&first, filled(100)).unwrap();
    let additional = db.save_drafts(&second, vec![tab("a second connection")]);
    assert_eq!(
        db.drafts(&first).len(),
        100,
        "Another owner's saved tabs were removed"
    );
    assert_eq!(additional, Err(Failure::Capacity));
    assert_eq!(db.drafts(&second).len(), 0);
}

#[test]
fn an_ineligible_edit_does_not_erase_the_last_valid_snapshot() {
    let mut db = Library::default();
    let owner = profile(&mut db, "remember");
    let safe = tab("before");
    db.save_drafts(&owner, vec![safe.clone()]).unwrap();
    let stats = db.save_drafts(&owner, vec![tab("token")]).unwrap();
    assert_eq!(stats.omitted, 1);
    assert!(db.drafts(&owner) == [safe], "Last safe draft was lost");
}

#[test]
fn replay_paused_tabs_preserves_multiplicity_conditions_and_selection() {
    let mut db = Library::default();
    let a = profile(&mut db, "a");
    let same = tab("相同");
    let mut changed = same.clone();
    changed.condition = Some(Box::new(Condition {
        field: "city".into(),
        value: "上海".into(),
        ..Default::default()
    }));
    db.save_drafts(&a, vec![same.clone(), changed.clone(), same.clone()])
        .unwrap();
    db.configure(
        &a,
        Preferences {
            drafts: false,
            history: History::Summary,
        },
    )
    .unwrap();
    let mut existing = same.clone();
    existing.active = false;
    let extra = db.resume_drafts(&a, vec![tab("active"), existing]).unwrap();
    assert_eq!(extra.len(), 2);
    assert!(extra[0].condition == changed.condition);
    assert!(extra[1].condition.is_none());
    assert!(!extra.iter().any(|x| x.active));
    assert_eq!(db.profile(&a).unwrap().prefs.history, History::Summary);
    assert!(db.profile(&a).unwrap().prefs.drafts);
    assert_eq!(db.drafts(&a).len(), 4);
    assert!(db.drafts(&a)[0].active);
    assert!(matches!(
        db.resume_drafts(&a, vec![same]),
        Err(Failure::Changed)
    ));
    db.configure(&a, Preferences::default()).unwrap();
    let previous = db.drafts(&a).to_vec();
    assert!(db.resume_drafts(&a, previous.clone()).unwrap().is_empty());
    assert!(db.drafts(&a) == previous);
}

#[test]
fn resume_is_atomic_when_sensitive_too_large_or_over_capacity() {
    let mut db = Library::default();
    let owner = profile(&mut db, "original");
    let safe = tab("valid");
    db.save_drafts(&owner, vec![safe.clone()]).unwrap();
    db.configure(&owner, Preferences::default()).unwrap();
    for current in [
        vec![tab("token")],
        filled(100),
        vec![tab(&"x".repeat(256 * 1024)); 8],
    ] {
        assert!(db.resume_drafts(&owner, current).is_err());
        assert!(db.drafts(&owner) == [safe.clone()]);
        assert!(!db.profile(&owner).unwrap().prefs.drafts);
    }
    let mut same = safe.clone();
    same.active = false;
    assert!(db.resume_drafts(&owner, vec![same]).unwrap().is_empty());
    assert!(db.drafts(&owner) == [safe]);
}

#[test]
fn editing_one_unsafe_tab_preserves_its_last_safe_text_while_others_save() {
    let mut db = Library::default();
    let a = profile(&mut db, "a");
    let b = profile(&mut db, "b");
    let mut session = DraftSession::default();
    let safe = tab("safe");
    session
        .save(
            &mut db,
            &a,
            vec![(1, tab("closed")), (9, safe.clone()), (2, tab("sibling"))],
        )
        .unwrap();
    let mut safe_edit = tab("北京");
    safe_edit.active = false;
    let change = vec![
        (2, safe_edit.clone()),
        (9, tab("token")),
        (10, tab("password")),
    ];
    let result = session.save(&mut db, &a, change).unwrap();
    assert_eq!(
        result,
        Saved {
            saved: 1,
            omitted: 2,
            retained: 1
        }
    );
    assert!(db.drafts(&a) == [safe_edit.clone(), safe.clone()]);
    assert_eq!(
        session.save(&mut db, &a, vec![(9, tab("new")), (9, tab("duplicate"))]),
        Err(Failure::Duplicate)
    );
    assert!(db.drafts(&a) == [safe_edit, safe]);
    let filtered = session.save(&mut db, &b, vec![(9, tab("token"))]).unwrap();
    assert_eq!(filtered.retained, 0);
    assert!(db.drafts(&b).is_empty());
    assert_eq!(
        session.save(&mut db, &a, vec![(9, tab("wrong binding"))]),
        Err(Failure::Changed)
    );
    let mut reopened = DraftSession::restored(&a, [52, 53].into_iter());
    let r = reopened
        .save(
            &mut db,
            &a,
            vec![(53, tab("after restart")), (54, tab("token"))],
        )
        .unwrap();
    assert_eq!(r.saved, 1);
    assert_eq!(r.retained, 0);
    assert_eq!(db.drafts(&a)[0].body, "after restart");
}

#[test]
fn exhausted_byte_budget_keeps_both_libraries_and_previous_binding() {
    let mut db = Library::default();
    let a = profile(&mut db, "a");
    let b = profile(&mut db, "b");
    let mut session = DraftSession::default();
    let big = tab(&"x".repeat(256 * 1024));
    db.save_drafts(&a, vec![big.clone(); 7]).unwrap();
    session.save(&mut db, &b, vec![(1, tab("small"))]).unwrap();
    assert_eq!(
        session.save(&mut db, &b, vec![(8, big)]),
        Err(Failure::Capacity)
    );
    assert_eq!(db.drafts(&a).len(), 7);
    assert_eq!(db.drafts(&b)[0].body, "small");
    assert_eq!(
        session
            .save(&mut db, &b, vec![(1, tab("password"))])
            .unwrap()
            .retained,
        1
    );
    db.clear_drafts(&a);
    session
        .save(&mut db, &b, vec![(1, tab("recovered"))])
        .unwrap();
    assert_eq!(db.drafts(&b)[0].body, "recovered");
}

#[test]
fn a_full_paused_workspace_replaces_the_unused_placeholder_without_an_extra_tab() {
    let mut db = Library::default();
    let owner = profile(&mut db, "full");
    let mut all = filled(100);
    all[0].active = false;
    all[83].active = true;
    db.save_drafts(&owner, all.clone()).unwrap();
    db.configure(&owner, Preferences::default()).unwrap();
    let reopened = db.resume_drafts(&owner, Vec::new()).unwrap();
    assert!(reopened == all);
    assert!(db.drafts(&owner) == reopened);
    let mut session = DraftSession::restored(&owner, 10..110);
    let edits = reopened
        .into_iter()
        .enumerate()
        .map(|(idx, t)| (idx + 10, t))
        .collect();
    assert_eq!(session.save(&mut db, &owner, edits).unwrap().saved, 100);
    assert!(db.drafts(&owner) == all);
}

#[test]
fn a_failed_resume_does_not_publish_partial_preferences_or_replace_another_snapshot() {
    let mut store = Store::volatile();
    let a = profile(store.edit(), "one");
    let b = profile(store.edit(), "two");
    store.edit().save_drafts(&a, vec![tab("keep")]).unwrap();
    store.edit().save_drafts(&b, filled(99)).unwrap();
    store.edit().configure(&a, Preferences::default()).unwrap();
    let rev = store.revision();
    assert!(matches!(
        store.transaction(|db| db.resume_drafts(&a, vec![tab("new")])),
        Err(Failure::Capacity)
    ));
    assert_eq!(store.revision(), rev);
    assert!(!store.read().profile(&a).unwrap().prefs.drafts);
    assert_eq!(store.read().drafts(&a)[0].body, "keep");
    assert_eq!(store.read().drafts(&b).len(), 99);
}
