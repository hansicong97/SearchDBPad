#![forbid(unsafe_code)]
//! Sender-scoped read-only client. Each preview window must own its Session.
//! All public failures are fixed V1 envelopes, never Debug-printed transport errors.
mod catalog;
mod codec;
mod connection;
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
#[doc(hidden)]
pub use codec::parse as parse_input;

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
        let generation = {
            let mut state = self.0.lock().unwrap();
            state.generation += 1;
            state.request.take();
            state.server = None;
            state.generation
        };
        let mut server = Server::new(input)?;
        let version = server.detect().await?;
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
        server.resource(resource)?;
        let fields = server.schema(resource).await?;
        self.current(&server, fields)
    }

    /// One active query per window. A cancellation removes the request before
    /// waking the receiver. Success cannot race a positive cancel acknowledgement.
    pub async fn query(&self, message: &str) -> Reply {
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
            result=server.query(&request)=>result,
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
