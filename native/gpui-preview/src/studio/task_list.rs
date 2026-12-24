//! Session-only task receipts. The board never keeps scripts, headers or
//! server error text. Acknowledging a stop does not mark a task finished.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Phase {
    Accepted,
    Running,
    Stopping,
    Cancelled,
    Failed,
    Done,
    Unknown,
}
impl Phase {
    pub fn title(self) -> &'static str {
        match self {
            Self::Accepted => "已提交",
            Self::Running => "执行中",
            Self::Stopping => "已请求停止",
            Self::Cancelled => "已取消",
            Self::Failed => "有错误",
            Self::Done => "已完成",
            Self::Unknown => "状态待核对",
        }
    }
    pub fn pending(self) -> bool {
        matches!(self, Self::Accepted | Self::Running | Self::Stopping)
    }
}
pub(super) struct Row {
    pub id: String,
    pub label: String,
    pub phase: Phase,
    pub counts: String,
    pub cancellable: bool,
    revision: u64,
}
impl Row {
    fn update(&mut self, value: &Value) {
        let settled = value["completed"] == true;
        let data = if settled {
            &value["counts"]
        } else {
            &value["task"]["status"]
        };
        let read = |key: &str| data[key].as_u64().unwrap_or_default();
        self.revision += 1;
        self.cancellable = !settled && value["task"]["cancellable"] == true;
        let errors = value["failed"] == true
            || value["failureCount"].as_u64().unwrap_or(0) > 0
            || data["timed_out"] == true;
        self.phase = if !value["completed"].is_boolean() {
            Phase::Unknown
        } else if settled && value["cancelled"] == true {
            Phase::Cancelled
        } else if settled && errors {
            Phase::Failed
        } else if settled {
            Phase::Done
        } else if self.phase == Phase::Stopping || value["cancelled"] == true {
            Phase::Stopping
        } else {
            Phase::Running
        };
        self.counts = if data.get("total").is_some() {
            format!(
                "共 {}   新增 {}   更新 {}   删除 {}   冲突 {}",
                read("total"),
                read("created"),
                read("updated"),
                read("deleted"),
                read("version_conflicts")
            )
        } else {
            String::new()
        };
    }
}
#[derive(Default)]
pub(crate) struct TaskList {
    pub(super) rows: Vec<Row>,
    cursor: usize,
}
impl TaskList {
    pub(crate) fn outstanding(&self) -> usize {
        self.rows.iter().filter(|r| r.phase.pending()).count()
    }
    fn track(&mut self, id: &str, title: &str) -> &mut Row {
        if let Some(i) = self.rows.iter().position(|r| r.id == id) {
            return &mut self.rows[i];
        }
        if self.rows.len() >= 80 {
            let i = self
                .rows
                .iter()
                .rposition(|r| !r.phase.pending())
                .unwrap_or(self.rows.len() - 1);
            self.rows.remove(i);
        }
        self.rows.insert(
            0,
            Row {
                id: id.into(),
                label: title.into(),
                phase: Phase::Accepted,
                counts: String::new(),
                cancellable: false,
                revision: 0,
            },
        );
        &mut self.rows[0]
    }
    fn pending(&mut self) -> Option<(String, u64)> {
        for _ in 0..self.rows.len() {
            let pos = self.cursor % self.rows.len();
            self.cursor = (pos + 1) % self.rows.len();
            let r = &self.rows[pos];
            if r.phase.pending() {
                return Some((r.id.clone(), r.revision));
            }
        }
        None
    }
    fn apply(&mut self, id: &str, revision: u64, result: Reply) {
        let Some(r) = self
            .rows
            .iter_mut()
            .find(|r| r.id == id && r.revision == revision)
        else {
            return;
        };
        match result {
            Ok(value) => r.update(&value),
            Err(_) => {
                r.revision += 1;
                r.phase = Phase::Unknown;
                r.cancellable = false
            }
        }
    }
}

impl Workbench {
    pub(super) fn update_tasks(&mut self, data: &Value, cx: &mut Context<Self>) {
        let work = self.panel().work;
        let label = work.label();
        let name = val(&self.panel().principal, cx);
        let list = &mut self.active_mut().tasks;
        match work {
            Work::Read(Inspect::Tasks) => {
                if let Some(rows) = data.as_array() {
                    for row in rows.iter().take(50).rev() {
                        let Some(id) = row["task"].as_str() else {
                            continue;
                        };
                        let status = &row["status"];
                        let kind = match status["action"].as_str() {
                            Some(s) if s.ends_with("reindex") => "重建索引",
                            Some(s) if s.ends_with("delete/byquery") => "按查询删除",
                            Some(s) if s.ends_with("update/byquery") => "按查询更新",
                            _ => "后台任务",
                        };
                        let entry = list.track(id, kind);
                        if entry.phase.pending() || entry.phase == Phase::Unknown {
                            entry.update(&json!({"completed":false,"task":status,"cancelled":status["cancelled"]}));
                        }
                    }
                }
            }
            Work::Read(Inspect::Task) => list.track(&name, "后台任务").update(data),
            Work::Write(
                Action::Reindex
                | Action::UpdateByQuery
                | Action::DeleteByQuery
                | Action::CancelTask,
            ) => {
                let Some(id) = data["task"].as_str() else {
                    return;
                };
                let row = list.track(id, label);
                if data["cancelRequested"] == true
                    && !matches!(row.phase, Phase::Done | Phase::Failed | Phase::Cancelled)
                {
                    row.phase = Phase::Stopping;
                    row.revision += 1;
                }
            }
            _ => return,
        }
        self.schedule_status(cx);
    }
    // Poll one receipt at a time while the task page is visible. Never take
    // focus, interrupt a form, or publish an older result after a manual read.
    fn schedule_status(&mut self, cx: &mut Context<Self>) {
        if self.panel().page != Tasks
            || self.panel().polling
            || !self.active().tasks.rows.iter().any(|r| r.phase.pending())
        {
            return;
        }
        let owner = self.panel().id;
        self.panel_mut().polling = true;
        let tick = cx.background_executor().timer(Duration::from_millis(1400));
        cx.spawn(async move |this, cx| {
            tick.await;
            let Ok(Some((id, rev, job))) = this.update(cx, |s, cx| {
                let p = s.panel.as_mut().filter(|p| p.id == owner)?;
                if p.busy() || p.prompt.is_some() {
                    p.polling = false;
                    s.schedule_status(cx);
                    return None;
                }
                let Some((id, rev)) = s.active_mut().tasks.pending() else {
                    s.panel_mut().polling = false;
                    return None;
                };
                let connection = s.active().connection_id();
                let session = s.active().session.clone();
                let key = id.clone();
                let job = s.runtime.spawn(async move {
                    session.inspect(&connection, Inspect::Task, "", &key).await
                });
                Some((id, rev, job))
            }) else {
                return;
            };
            let value = job.await.unwrap_or(Err(Value::Null));
            let _ = this.update(cx, |s, cx| {
                if s.panel.as_ref().is_none_or(|p| p.id != owner) {
                    return;
                }
                s.panel_mut().polling = false;
                s.active_mut().tasks.apply(&id, rev, value);
                cx.notify();
                s.schedule_status(cx);
            });
        })
        .detach();
    }
    pub(super) fn task_action(
        &mut self,
        id: &str,
        stop: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel().busy() || self.composing(w, cx) || self.panel().modified {
            self.panel_error("请先完成当前编辑或读取", cx);
            return;
        }
        let op = if stop {
            Work::Write(Action::CancelTask)
        } else {
            Work::Read(Inspect::Task)
        };
        self.choose_work(op, w, cx);
        set(&self.panel().principal, id, w, cx);
        if stop {
            self.prepare_write(w, cx)
        } else {
            self.inspect(w, cx)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Phase, TaskList};
    use serde_json::json;
    #[test]
    fn task_receipts_reject_stale_polls_and_do_not_assume_stop_succeeded() {
        let mut list = TaskList::default();
        list.track("n:1", "write");
        list.track("n:2", "read");
        let (id, rev) = list.pending().unwrap();
        assert_ne!(list.pending().unwrap().0, id);
        let r = list.track(&id, "other");
        r.phase = Phase::Stopping;
        r.revision += 1;
        list.apply(&id, rev, Ok(json!({"completed":true})));
        let r = list.track(&id, "other");
        assert_eq!(r.phase, Phase::Stopping);
        r.update(&json!({"completed":false,"cancelled":true}));
        assert_eq!(r.phase, Phase::Stopping);
        r.update(&json!({"completed":true,"cancelled":true}));
        assert_eq!(r.phase, Phase::Cancelled);
        r.update(&json!({"completed":true,"failureCount":1}));
        assert_eq!(r.phase, Phase::Failed);
        r.update(&json!({"completed":true,"counts":{"total":2,"updated":2}}));
        assert_eq!(r.phase, Phase::Done);
        assert!(r.counts.contains("更新 2"));
    }
}
