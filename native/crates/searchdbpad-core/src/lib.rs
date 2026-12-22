#![forbid(unsafe_code)]

//! Engine-neutral domain contracts for SearchDBPad's future native backend.
//!
//! The crate deliberately has no network, persistence, IPC, or Tauri
//! dependencies. Those concerns belong to the native integration layer and
//! can be added without coupling the domain contracts to a particular engine.

pub mod capability;
pub mod connection;
pub mod error;
pub mod job;
pub mod request;
pub mod wire;

pub use capability::{Capability, CapabilityManifest, CapabilitySet, ResourceModel};
pub use connection::{
    AuthType, ConnectionMetadata, CredentialRef, PersistedConnectionMetadata, SearchEngineType,
};
pub use error::{CoreError, ErrorCode, Operation};
pub use job::{JobState, JobStatus};
pub use request::RequestContext;
