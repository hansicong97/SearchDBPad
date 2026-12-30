use super::{Active, Completion::*, FirstPage, matches_response};
use serde_json::json;
use std::time::Instant;
use tokio::runtime::Builder;

fn pending(sequence: u64, abort: tokio::task::AbortHandle) -> Active {
    Active {
        record: None,
        submitted_at: Instant::now(),
        sequence,
        message: String::new(),
        abort,
        invalidation: Default::default(),
        start: Instant::now(),
        stopped: true,
        snapshot: None,
        #[cfg(feature = "probe")]
        finished: Default::default(),
        #[cfg(feature = "probe")]
        snapshot_at_stop: false,
    }
}

#[test]
fn requesting_abort_does_not_unlock_the_editor() {
    // No background worker on a current-thread runtime. abort() is observable
    // before the executor actually drops this future.
    let runtime = Builder::new_current_thread().build().unwrap();
    let task = runtime.spawn(std::future::pending::<()>());
    let mut slot = Some(pending(1, task.abort_handle()));
    task.abort();
    assert!(Active::take_completed(&mut slot, 1, BeforeDraw).is_none());
    assert!(runtime.block_on(task).unwrap_err().is_cancelled());
    assert!(Active::take_completed(&mut slot, 1, BeforeDraw).is_some());
    assert!(Active::take_completed(&mut slot, 1, Join).is_none());
}

#[test]
fn stopped_or_closing_requests_keep_known_access_failures_until_completion() {
    let runtime = Builder::new_current_thread().build().unwrap();
    for source in [BeforeDraw, Join] {
        let task = runtime.spawn(async {});
        let active = pending(9, task.abort_handle());
        let issue = super::query_failure(&json!({"payload":{"code":"auth_failed"}}));
        active.invalidation.set(issue).unwrap();
        runtime.block_on(task).unwrap();
        let mut slot = Some(active);
        assert!(Active::take_completed(&mut slot, 8, source).is_none());
        let done = Active::take_completed(&mut slot, 9, source).unwrap();
        assert_eq!(done.invalidation.get(), Some(&issue));
        assert!(Active::take_completed(&mut slot, 9, Join).is_none());
    }
}

#[test]
fn neither_late_callback_can_clear_a_rerun() {
    let runtime = Builder::new_current_thread().build().unwrap();
    let task = runtime.spawn(async {});
    let abort = task.abort_handle();
    runtime.block_on(task).unwrap();
    let mut slot = Some(pending(2, abort));
    for source in [Join, BeforeDraw] {
        assert!(Active::take_completed(&mut slot, 1, source).is_none());
    }
    assert!(Active::take_completed(&mut slot, 2, Join).is_some());
    assert!(Active::take_completed(&mut slot, 2, BeforeDraw).is_none());
}

#[test]
fn a_frame_cannot_discard_a_successful_query() {
    let runtime = Builder::new_current_thread().build().unwrap();
    let task = runtime.spawn(async {});
    let mut active = pending(1, task.abort_handle());
    active.stopped = false;
    runtime.block_on(task).unwrap();
    let mut slot = Some(active);
    assert!(Active::take_completed(&mut slot, 1, BeforeDraw).is_none());
    assert!(Active::take_completed(&mut slot, 1, Join).is_some());
}

#[test]
fn only_the_completing_callback_releases_a_waiting_browse() {
    let runtime = Builder::new_current_thread().build().unwrap();
    for (stopped, completion) in [(false, Join), (true, Join), (true, BeforeDraw)] {
        let task = runtime.spawn(async {});
        let mut active = pending(1, task.abort_handle());
        active.stopped = stopped;
        let mut slot = Some(active);
        let mut waiting = [Some(FirstPage::new("a".into(), "orders", 1, 50).unwrap())];
        let running = slot.as_ref().map(|_| 7);
        assert!(FirstPage::take_next(running, waiting.iter_mut().enumerate()).is_none());
        runtime.block_on(task).unwrap();
        assert!(Active::take_completed(&mut slot, 1, completion).is_some());
        let (_, first) = FirstPage::take_next(None, waiting.iter_mut().enumerate()).unwrap();
        assert!(first.matches(&json!({"connectionId":"a"}), "orders", 1, &first.body));
        for late in [BeforeDraw, Join] {
            assert!(Active::take_completed(&mut slot, 1, late).is_none());
            assert!(FirstPage::take_next(None, waiting.iter_mut().enumerate()).is_none());
        }
    }
}

#[test]
fn closing_queued_tabs_skips_them_and_other_connections_run_independently() {
    let browse = |id: &str, name| Some(FirstPage::new(id.into(), name, 0, 50).unwrap());
    let mut tabs = vec![
        None,
        browse("a", "skip"),
        browse("a", "orders"),
        browse("a", "items"),
    ];
    let mut other = [browse("b", "orders")];
    assert!(FirstPage::take_next(Some(9), tabs.iter_mut().enumerate()).is_none());
    let (_, b) = FirstPage::take_next(None, other.iter_mut().enumerate()).unwrap();
    assert!(b.matches(&json!({"connectionId":"b"}), "orders", 0, &b.body));
    tabs.remove(1);
    tabs.remove(0);
    for (i, target) in ["orders", "items"].into_iter().enumerate() {
        let (pos, first) = FirstPage::take_next(None, tabs.iter_mut().enumerate()).unwrap();
        assert_eq!(pos, i);
        assert!(first.matches(&json!({"connectionId":"a"}), target, 0, &first.body));
        assert!(FirstPage::take_next(Some(10 + i), tabs.iter_mut().enumerate()).is_none());
    }
    assert!(FirstPage::take_next(None, tabs.iter_mut().enumerate()).is_none());
}

#[test]
fn a_new_target_or_edited_dsl_cannot_reuse_a_first_page_or_old_response() {
    let a = json!({"connectionId":"a"});
    let b = json!({"connectionId":"b"});
    let first = FirstPage::new("a".into(), "orders", 0, 50).unwrap();
    assert!(!first.matches(&a, "orders", 0, r#"{"size":1}"#));
    assert!(!first.matches(&a, "orders", 1, &first.body));
    assert!(!first.matches(&a, "items", 0, &first.body));
    assert!(!first.matches(&b, "orders", 0, &first.body));
    let reply = json!({"connectionId":"a","resourceName":"orders","requestSeq":3});
    assert!(matches_response(&reply, &a, "orders", 3));
    assert!(!matches_response(&reply, &a, "orders", 4));
    assert!(!matches_response(&reply, &a, "items", 3));
    assert!(!matches_response(&reply, &b, "orders", 3));
}
