//! A server that is in use, and whether it may be.

use anyrig_base::{clock::Clock, home::Home};
use anyrig_store::Store;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::NodeId,
    money::Usd,
    record::Record,
    server::ServerState,
    words::{clean, span},
};
use jiff::Timestamp;

use crate::{Access, Limits, Own, not_confirmed};

/// What config.toml says of an own server, for work on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub way: Own,
    /// The folder there under which every computer that uses it has a folder of its own.
    pub folder: String,
    /// What an hour costs the person. It is kept with each run, so a later change makes no history untrue.
    pub price_per_hour: Usd,
}

/// One server, rented or the person's own, for a person or a program that wants to work on it.
pub struct Host<'a> {
    pub home: &'a Home,
    pub store: &'a Store,
    pub node: &'a NodeId,
    pub clock: &'a dyn Clock,
    /// The server's record.
    pub record: &'a Record,
    pub limits: Limits,
    /// For an own server what config.toml says of it, or why nobody may work on it. Nothing for a rented one.
    pub own: Option<Result<Entry, Refusal>>,
}

impl Host<'_> {
    pub(crate) fn access(&self) -> Access {
        match &self.own {
            Some(Ok(own)) => Access::to_own(self.home, &own.way, self.limits),
            _ => Access::new(self.home, &self.record.id, self.limits),
        }
    }

    pub(crate) const fn is_own(&self) -> bool {
        self.record.own_server().is_some()
    }

    /// The folder of this computer on an own server. Its ID is part of the path, because two computers may send
    /// a project of the same name there.
    pub(crate) fn work_folder(&self) -> Option<String> {
        let own = self.own.as_ref()?.as_ref().ok()?;
        Some(format!("{}/{}", own.folder, self.node))
    }

    /// When it ends by itself, and nothing for the person's own server, which has no end. Refuses a rented one
    /// that has not proved such an end, or that is past it, because work on it would run without a limit, or on
    /// nothing.
    pub fn end(&self) -> Result<Option<Timestamp>, Refusal> {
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
        if let Some(own) = record.own_server() {
            if own.forgotten_at.is_some() {
                return Err(Refusal::new(
                    Cause::NotFound,
                    format!("Your own server {called} was taken out of anyrig"),
                    "Add it again: anyrig server add",
                ));
            }
            return match &self.own {
                Some(Ok(entry)) if entry.way.known.is_some() => Ok(None),
                Some(Err(why)) => Err(why.clone()),
                _ => Err(not_confirmed(&record.name)),
            };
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
        Ok(Some(end))
    }
}
