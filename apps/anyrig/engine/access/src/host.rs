//! A server that is in use, and whether it may be.

use std::fmt;

use anyrig_base::{clock::Clock, home::Home};
use anyrig_provider_contract::Provider;
use anyrig_store::Store;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::NodeId,
    record::Record,
    server::ServerState,
    words::{clean, span},
};
use jiff::{SignedDuration, Timestamp};
use tokio::sync::OnceCell;

use crate::{Access, Limits, Way, link};

/// One rented server, for a person or a program that wants to work on it.
pub struct Host<'a> {
    pub home: &'a Home,
    pub store: &'a Store,
    pub node: &'a NodeId,
    pub clock: &'a dyn Clock,
    /// The server's record.
    pub record: &'a Record,
    pub limits: Limits,
    pub reach: Reach<'a>,
}

type Open<'a> = Box<dyn Fn() -> Result<Box<dyn Provider>, Refusal> + 'a>;

/// Which way leads to a server. Its provider is asked once, and only when something has to go there.
pub struct Reach<'a> {
    open: Option<Open<'a>>,
    way: OnceCell<Access>,
}

impl<'a> Reach<'a> {
    /// Over ssh, for whoever knows that already.
    pub const fn ssh() -> Self {
        Self {
            open: None,
            way: OnceCell::const_new(),
        }
    }

    /// The way that the provider names, which this opens.
    pub fn of(open: impl Fn() -> Result<Box<dyn Provider>, Refusal> + 'a) -> Self {
        Self {
            open: Some(Box::new(open)),
            way: OnceCell::new(),
        }
    }
}

impl fmt::Debug for Reach<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reach")
            .field("way", &self.way)
            .finish_non_exhaustive()
    }
}

impl Host<'_> {
    pub(crate) async fn access(&self) -> Result<Access, Refusal> {
        self.reach
            .way
            .get_or_try_init(|| self.open())
            .await
            .cloned()
    }

    async fn open(&self) -> Result<Access, Refusal> {
        let ssh = Access::new(self.home, &self.record.id, self.limits);
        // A server that was started with ssh has its config here. Then no provider is asked, because a login
        // there that ran out must not keep a person away from what runs.
        let Some(open) = self.reach.open.as_ref().filter(|_| !ssh.is_pointed()) else {
            return Ok(ssh);
        };
        let server = self.record.server();
        let Some(provider_id) = server.and_then(|server| server.provider_id.as_deref()) else {
            return Ok(ssh);
        };
        let provider = open()?;
        let id = &self.record.id;
        let whom = (&*provider, provider_id);
        let access = Access::way_to(self.home, id, self.limits, self.clock, whom).await?;
        // Its end was proved once, and what holds it is a program that the person's own commands can end. So
        // it has to show it again before anything else runs there.
        if let Some(found) = &access.found {
            let end = found.end.as_ref().map_err(|why| link::no_end(id, why))?;
            let most = self.end()?;
            // The machine counts in whole seconds.
            if end.duration_since(most) > SignedDuration::from_secs(1) {
                return Err(link::no_end(
                    id,
                    "it goes by a later end than the one that it proved",
                ));
            }
        }
        Ok(access)
    }

    /// What a person should know of the way that was taken. Nothing before something went there.
    pub fn news(&self) -> Option<String> {
        let found = self.reach.way.get()?.found.as_ref()?;
        found.was_gone.then(|| link::started_again(&self.record.id))
    }

    /// Refuses where there is no ssh that a shell or another program could use.
    pub(crate) async fn over_ssh(&self) -> Result<Access, Refusal> {
        let access = self.access().await?;
        match access.way {
            Way::Ssh => Ok(access),
            Way::Link(_) => Err(link::no_ssh(&self.record.id)),
        }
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
