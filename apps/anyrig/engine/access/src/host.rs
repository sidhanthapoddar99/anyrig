//! A server that is in use, and whether it may be.

use std::fmt;

use anyrig_base::{clock::Clock, home::Home};
use anyrig_provider_contract::Provider;
use anyrig_store::Store;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    money::Usd,
    record::Record,
    server::ServerState,
    words::{clean, span},
};
use jiff::{SignedDuration, Timestamp};
use tokio::sync::OnceCell;

use crate::{Access, Limits, Own, Way, link, not_confirmed};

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
    pub route: Route<'a>,
}

type Open<'a> = Box<dyn Fn() -> Result<Box<dyn Provider>, Refusal> + 'a>;

/// Which way leads to a server. This is the one place that decides it, and only when something has to go there.
pub struct Route<'a> {
    to: To<'a>,
    way: OnceCell<Access>,
}

/// Who knows the way.
enum To<'a> {
    /// A rented one, over ssh.
    Rented,
    /// A rented one. Its provider says whether ssh reaches it, or only a connection of its own.
    AsProviderSays(Open<'a>),
    /// The person's own one, or why nobody may work on it.
    Own(Box<Result<Entry, Refusal>>),
}

impl<'a> Route<'a> {
    /// To a rented server over ssh, for whoever knows that already.
    pub const fn ssh() -> Self {
        Self::to(To::Rented)
    }

    /// To a rented server, by the word of its provider, which this opens.
    pub fn rented(open: impl Fn() -> Result<Box<dyn Provider>, Refusal> + 'a) -> Self {
        Self::to(To::AsProviderSays(Box::new(open)))
    }

    /// To one of the person's own servers, by what config.toml says of it.
    pub fn own(entry: Result<Entry, Refusal>) -> Self {
        Self::to(To::Own(Box::new(entry)))
    }

    const fn to(to: To<'a>) -> Self {
        Self {
            to,
            way: OnceCell::const_new(),
        }
    }
}

impl fmt::Debug for Route<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Route")
            .field("way", &self.way)
            .finish_non_exhaustive()
    }
}

impl Host<'_> {
    pub(crate) async fn access(&self) -> Result<Access, Refusal> {
        let way = self.route.way.get_or_try_init(|| self.open());
        way.await.cloned()
    }

    async fn open(&self) -> Result<Access, Refusal> {
        let ssh = Access::new(self.home, &self.record.id, self.limits);
        let open = match &self.route.to {
            To::Rented => return Ok(ssh),
            To::Own(entry) => {
                let entry = entry.as_ref().as_ref().map_err(Clone::clone)?;
                return Ok(Access::to_own(self.home, &entry.way, self.limits));
            }
            // A server that was started with ssh has its config here. Then no provider is asked, because a login
            // there that ran out must not keep a person away from what runs.
            To::AsProviderSays(_) if ssh.is_pointed() => return Ok(ssh),
            To::AsProviderSays(open) => open,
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
            // The machine counts in whole seconds.
            let is_later = |most| end.duration_since(most) > SignedDuration::from_secs(1);
            if self.end()?.is_none_or(is_later) {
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
        let found = self.route.way.get()?.found.as_ref()?;
        found.was_gone.then(|| link::started_again(&self.record.id))
    }

    /// Refuses where there is no ssh that a shell or another program could use, with this refusal. A record that
    /// says so already spares the machine the question.
    pub(crate) async fn over_ssh(
        &self,
        refusal: impl Fn(&RecordId) -> Refusal,
    ) -> Result<Access, Refusal> {
        let id = &self.record.id;
        if self.record.server().is_some_and(|server| server.is_linked) {
            return Err(refusal(id));
        }
        let access = self.access().await?;
        match access.way {
            Way::Rented | Way::Own(_) => Ok(access),
            Way::Link(_) => Err(refusal(id)),
        }
    }

    /// Whether somebody could work on it now: the login and the server's own key are right, and a command runs there.
    pub async fn answers(&self) -> Result<(), Refusal> {
        let without_ssh = |id: &RecordId| {
            Refusal::new(
                Cause::Unsupported,
                format!("No ssh reaches server {id}"),
                "Work on it with anyrig exec",
            )
        };
        match self.over_ssh(without_ssh).await {
            Ok(access) => access.answers().await,
            // Its start proved the way that its provider offers.
            Err(why) if why.cause == Cause::Unsupported => Ok(()),
            Err(why) => Err(why),
        }
    }

    /// What config.toml says of an own server. Nothing for a rented one, and for one on which nobody may work.
    pub(crate) fn entry(&self) -> Option<&Entry> {
        match &self.route.to {
            To::Own(entry) => entry.as_ref().as_ref().ok(),
            _ => None,
        }
    }

    pub(crate) const fn is_own(&self) -> bool {
        self.record.own_server().is_some()
    }

    /// The folder of this computer on an own server. Its ID is part of the path, because two computers may send
    /// a project of the same name there.
    pub(crate) fn work_folder(&self) -> Option<String> {
        Some(format!("{}/{}", self.entry()?.folder, self.node))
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
            let To::Own(entry) = &self.route.to else {
                return Err(not_confirmed(&record.name));
            };
            return match &**entry {
                Ok(entry) if entry.way.known.is_some() => Ok(None),
                Ok(_) => Err(not_confirmed(&record.name)),
                Err(why) => Err(why.clone()),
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
