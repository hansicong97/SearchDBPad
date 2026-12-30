#![forbid(unsafe_code)]
//! Sender-scoped read-only client. Each preview window must own its Session.
//! All public failures are fixed V1 envelopes, never Debug-printed transport errors.
mod catalog;
mod codec;
mod connection;
#[cfg(feature = "desktop")]
pub mod desktop;
mod query;

use codec::{decode, envelope, error, public, to_json};
use connection::Server;
use searchdbpad_core::{
    wire::{self, ClientRequest},
    ErrorCode as Code, Operation as Op, RequestContext,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

pub type Reply = Result<Value, Value>;

/// Successful desktop query only. The original JSON stays off the V1 wire.
/// Never include this data in an error, trace, draft or diagnostic snapshot.
#[cfg(feature = "desktop")]
pub struct SearchResponse {
    pub envelope: Value,
    pub original: String,
    pub facts: QueryFacts,
}

/// Information lost when projecting a successful engine response onto V1.
/// A lower bound alone does not imply incomplete results.
#[cfg(feature = "desktop")]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryFacts {
    pub partial_results: bool,
    pub terminated_early: bool,
    pub untracked: bool,
}

#[cfg(feature = "desktop")]
#[derive(Default)]
struct QueryCapture {
    original: String,
    facts: QueryFacts,
    // A typed browsing preference, never a pass-through JSON parameter.
    min_exact_count: Option<u32>,
}
#[cfg(not(feature = "desktop"))]
type QueryCapture = ();

#[doc(hidden)]
pub use codec::parse as parse_input;

#[cfg(feature = "desktop")]
pub use connection::{requires_http_confirmation, SessionRoot};

/// Validate the shape of stored metadata. This never grants network access.
/// This operation sends no request and never accepts a password.
#[cfg(feature = "desktop")]
pub fn valid_endpoint(engine: &str, url: &str) -> bool {
    let mut record = searchdbpad_core::PersistedConnectionMetadata::new(
        "local",
        "Metadata",
        url,
        searchdbpad_core::AuthType::None,
    );
    record.engine_type = Some(engine.into());
    record.normalize().is_ok() && reqwest::Url::parse(url).is_ok()
}

#[derive(Default)]
pub struct Session(Mutex<State>);

#[derive(Default)]
struct State {
    generation: u64,
    server: Option<Arc<Server>>,
    request: Option<Pending>,
}
struct Pending {
    target: RequestContext,
    cancel: oneshot::Sender<()>,
}

impl State {
    fn server(&self, id: &str) -> Result<Arc<Server>, Value> {
        self.server
            .as_ref()
            .filter(|s| s.metadata.id() == id)
            .cloned()
            .ok_or_else(|| error(Code::ConnectionNotFound, Op::Connection))
    }
}

// If the host drops a future, release exactly its own request slot.
struct Guard<'a> {
    session: &'a Session,
    generation: u64,
}
impl Guard<'_> {
    fn finish(&self) -> bool {
        let mut state = self.session.0.lock().unwrap();
        state.generation == self.generation && state.request.take().is_some()
    }
}
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.finish();
    }
}

impl Session {
    /// Probing a new endpoint invalidates the previous session immediately.
    /// Supply a fresh connectionId for each attempt.
    pub async fn connect(&self, input: &str) -> Reply {
        self.connect_inner(false, Server::new(input)).await
    }

    #[cfg(feature = "desktop")]
    pub async fn connect_desktop(&self, input: &str) -> Reply {
        self.connect_inner(true, Server::new(input)).await
    }

    #[cfg(feature = "desktop")]
    pub async fn connect_confirmed_http(&self, input: &str, endpoint: &str) -> Reply {
        self.connect_inner(true, Server::with_confirmation(input, Some(endpoint)))
            .await
    }
    #[cfg(feature = "desktop")]
    pub async fn connect_with_root(&self, input: &str, root: connection::SessionRoot) -> Reply {
        self.connect_inner(true, Server::with_root(input, root))
            .await
    }

    async fn connect_inner(&self, desktop: bool, prepared: Result<Server, Value>) -> Reply {
        let generation = {
            let mut state = self.0.lock().unwrap();
            state.generation += 1;
            state.request.take();
            #[cfg(feature = "desktop")]
            if let Some(server) = &state.server {
                server.access.revoke();
            }
            state.server = None;
            state.generation
        };
        let mut server = prepared?;
        let version = server.detect().await?;
        #[cfg(feature = "desktop")]
        if desktop {
            server.enable_desktop(&version);
        }
        #[cfg(not(feature = "desktop"))]
        let _ = desktop;
        let mut message =
            to_json(wire::capabilities(&server.metadata, &server.manifest).map_err(public)?);
        message["kind"] = "connected".into();
        message["payload"]["version"] = version.into();
        message["payload"]["resourceKind"] = server.kind.into();
        let mut state = self.0.lock().unwrap();
        if state.generation != generation {
            return Err(error(Code::Cancelled, Op::Connection));
        }
        state.server = Some(Arc::new(server));
        Ok(message)
    }

    fn current(&self, server: &Arc<Server>, response: Value) -> Reply {
        let state = self.0.lock().unwrap();
        if !state
            .server
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, server))
        {
            return Err(error(Code::Cancelled, Op::Connection));
        }
        Ok(response)
    }

    pub async fn resources(&self, connection_id: &str) -> Reply {
        let server = self.0.lock().unwrap().server(connection_id)?;
        let resources = server.resources().await?;
        self.current(
            &server,
            envelope(
                "resources",
                json!({"connectionId":connection_id,"resources":resources}),
            ),
        )
    }

    pub async fn schema(&self, connection_id: &str, resource: &str) -> Reply {
        let server = self.0.lock().unwrap().server(connection_id)?;
        server.read_target(resource)?;
        let fields = server.schema(resource).await?;
        self.current(&server, fields)
    }

    /// One active query per window. A cancellation removes the request before
    /// waking the receiver. Success cannot race a positive cancel acknowledgement.
    pub async fn query(&self, message: &str) -> Reply {
        self.run_query(message, None).await
    }

    /// One request, with the bounded engine response retained for the active
    /// result view. Drop both values on cancellation or stale generation.
    #[cfg(feature = "desktop")]
    pub async fn query_with_response(&self, message: &str) -> Result<SearchResponse, Value> {
        self.browse_with_response(message, None).await
    }

    /// Ordinary desktop browse only. The established connection checks the
    /// engine and negotiated version again before adding a count preference.
    #[cfg(feature = "desktop")]
    pub async fn browse_with_response(
        &self,
        message: &str,
        min_exact_count: Option<u32>,
    ) -> Result<SearchResponse, Value> {
        let mut capture = QueryCapture {
            min_exact_count,
            ..Default::default()
        };
        let envelope = self.run_query(message, Some(&mut capture)).await?;
        Ok(SearchResponse {
            envelope,
            original: capture.original,
            facts: capture.facts,
        })
    }

    async fn run_query(&self, message: &str, capture: Option<&mut QueryCapture>) -> Reply {
        let ClientRequest::Query(request) = decode(message)? else {
            return Err(error(Code::InvalidRequest, Op::Query));
        };
        let target = request.context();
        let (tx, rx) = oneshot::channel();
        let (server, guard) = {
            let mut state = self.0.lock().unwrap();
            let server = state.server(&target.connection_id)?;
            if state.request.is_some() {
                return Err(error(Code::Conflict, Op::Query));
            }
            state.generation += 1;
            state.request = Some(Pending {
                target: target.clone(),
                cancel: tx,
            });
            (
                server,
                Guard {
                    session: self,
                    generation: state.generation,
                },
            )
        };
        let cancelled = || error(Code::Cancelled, Op::Query);
        let result = tokio::select! {
            biased;
            _=rx=>Err(cancelled()),
            result=server.query(&request, capture)=>result,
        };
        if guard.finish() {
            result
        } else {
            Err(cancelled())
        }
    }

    pub fn cancel(&self, message: &str) -> Reply {
        let ClientRequest::Cancel(target) = decode(message)? else {
            return Err(error(Code::InvalidRequest, Op::Cancel));
        };
        let mut state = self.0.lock().unwrap();
        let matched = state
            .request
            .as_ref()
            .is_some_and(|pending| pending.target.same_target(&target));
        if matched {
            if let Some(pending) = state.request.take() {
                let _ = pending.cancel.send(());
            }
        }
        Ok(to_json(wire::cancel_result(matched)))
    }
}
