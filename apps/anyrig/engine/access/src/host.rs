//! A server that is in use, and whether it may be.

use anyrig_base::{clock::Clock, home::Home};
use anyrig_store::Store;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::NodeId,
    record::Record,
    server::ServerState,
    words::{clean, span},
};
use jiff::Timestamp;

use crate::{Access, Limits};

/// One rented server, for a person or a program that wants to work on it.
pub struct Host<'a> {
    pub home: &'a Home,
    pub store: &'a Store,
    pub node: &'a NodeId,
    pub clock: &'a dyn Clock,
    /// The server's record.
    pub record: &'a Record,
    pub limits: Limits,
}

impl Host<'_> {
    pub(crate) fn access(&self) -> Access {
        Access::new(self.home, &self.record.id, self.limits)
    }

    /// When it ends by itself. Refuses a server that has not proved such an end, or that is past it, because
    /// work on it would run without a limit, or on nothing.
    pub fn end(&self) -> Result<Timestamp, Refusal> {
        let record = self.record;
        let (id, now) = (&record.id, self.clock.now());
        let called = format!("{} ({id})", clean(&record.name));
        if record.owner != *self.node {
            return Err(Refusal::new(
                Cause::NotOurs,
                format!(
                    "Server {called} belongs to another computer, {}",
                    record.owner
                ),
                "Do it on that computer",
            ));
        }
        let Some(server) = record.server() else {
            return Err(Refusal::new(
                Cause::NotFound,
                format!("Record {id} is no server"),
                "Give the ID of a server",
            ));
        };
        let not_now = |why: &str| {
            Refusal::new(
                Cause::NotHealthy,
                format!("Server {called} {why}"),
                format!("See how it stands: anyrig ps. End it: anyrig down {id}"),
            )
        };
        let end = match (server.state, server.proved_end) {
            (ServerState::Gone, _) => {
                return Err(Refusal::new(
                    Cause::NotFound,
                    format!("Server {called} is gone"),
                    "See what runs: anyrig ps. Start another: anyrig up",
                ));
            }
            (ServerState::Ending, _) => return Err(not_now("is being ended")),
            (ServerState::Proved, Some(end)) => end,
            _ => return Err(not_now("has not proved that it ends by itself")),
        };
        if end <= now {
            let past = span(now.duration_since(end));
            return Err(not_now(&format!("is past its end by {past}")));
        }
        Ok(end)
    }
}
