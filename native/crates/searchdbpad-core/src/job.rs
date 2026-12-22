use crate::request::valid_id;
use crate::{CoreError, ErrorCode, Operation};

/// Stable lifecycle states for long-running native work.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum JobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
}

/// Small, transport-neutral state snapshot for import, export, or other jobs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobState {
    pub id: String,
    pub status: JobStatus,
    pub completed: u64,
    pub total: Option<u64>,
    pub error_code: Option<ErrorCode>,
}

impl JobState {
    pub fn queued(id: impl Into<String>) -> Result<Self, CoreError> {
        let id = id.into();
        if !valid_id(&id) {
            return Err(CoreError::invalid(Operation::Job));
        }
        Ok(Self {
            id,
            status: JobStatus::Queued,
            completed: 0,
            total: None,
            error_code: None,
        })
    }

    pub fn start(&mut self) {
        if !self.status.is_terminal() {
            self.status = JobStatus::Running;
        }
    }

    pub fn report_progress(&mut self, completed: u64, total: Option<u64>) -> Result<(), CoreError> {
        if self.status.is_terminal() {
            return Ok(());
        }
        let total = total.or(self.total);
        if completed < self.completed || total.is_some_and(|limit| completed > limit) {
            return Err(CoreError::invalid(Operation::Job));
        }
        self.status = JobStatus::Running;
        self.completed = completed;
        self.total = total;
        Ok(())
    }

    pub fn succeed(&mut self) {
        if !self.status.is_terminal() {
            self.status = JobStatus::Succeeded;
            self.error_code = None;
        }
    }

    pub fn fail(&mut self, error_code: ErrorCode) {
        if error_code == ErrorCode::Cancelled {
            self.cancel();
        } else if !self.status.is_terminal() {
            self.status = JobStatus::Failed;
            self.error_code = Some(error_code);
        }
    }

    pub fn cancel(&mut self) {
        if !self.status.is_terminal() {
            self.status = JobStatus::Cancelled;
            self.error_code = Some(ErrorCode::Cancelled);
        }
    }
}
