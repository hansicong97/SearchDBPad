use super::{Active, Completion::*};
use std::time::Instant;
use tokio::runtime::Builder;

fn pending(sequence: u64, abort: tokio::task::AbortHandle) -> Active {
    Active {
        record: None,
        submitted_at: Instant::now(),
        sequence,
        message: String::new(),
        abort,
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
