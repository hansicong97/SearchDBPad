use crate::{CoreError, Operation};

/// Sequences and counts must survive a JavaScript number round trip.
pub const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

pub(crate) fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
        && !matches!(id, "." | "..")
}

fn valid_resource(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && !matches!(name, "." | "..")
        && !name
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | '?' | '#' | '%'))
}

/// The native host supplies sender identity separately. The transport never
/// accepts a client-provided sender, job ID, signal or cancellation token.
#[derive(Clone, Eq, PartialEq)]
pub struct RequestContext {
    pub connection_id: String,
    pub resource_name: Option<String>,
    pub request_seq: u64,
    pub request_id: Option<String>,
    pub job_id: Option<String>,
}

impl RequestContext {
    pub fn new(connection_id: impl Into<String>, request_seq: u64) -> Self {
        Self {
            connection_id: connection_id.into(),
            resource_name: None,
            request_seq,
            request_id: None,
            job_id: None,
        }
    }

    pub fn with_resource(mut self, resource_name: impl Into<String>) -> Self {
        self.resource_name = Some(resource_name.into());
        self
    }

    pub fn with_request_id(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }

    pub fn with_job_id(mut self, job_id: impl Into<String>) -> Self {
        self.job_id = Some(job_id.into());
        self
    }

    pub fn validate(&self, operation: Operation) -> Result<(), CoreError> {
        if !valid_id(&self.connection_id)
            || self.request_seq > MAX_SAFE_INTEGER
            || self.request_id.as_deref().is_some_and(|id| !valid_id(id))
            || self.job_id.as_deref().is_some_and(|id| !valid_id(id))
            || self
                .resource_name
                .as_deref()
                .is_some_and(|s| !valid_resource(s))
            || (operation == Operation::Query && self.resource_name.is_none())
        {
            return Err(CoreError::invalid(operation));
        }
        Ok(())
    }

    /// Compare only within a single host-owned sender scope. A missing
    /// resource is an exact absence, never a wildcard.
    pub fn same_target(&self, other: &Self) -> bool {
        self.connection_id == other.connection_id
            && self.resource_name == other.resource_name
            && self.request_seq == other.request_seq
    }
}
