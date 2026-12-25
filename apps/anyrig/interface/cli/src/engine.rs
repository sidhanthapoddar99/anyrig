//! What a command needs that changes something: the home's records, the config, the clock and the provider.

use anyrig_access::{Host, LIMITS};
use std::collections::BTreeSet;

use anyrig_base::{
    clock::Clock,
    home::Home,
    node::Node,
    proof::{Found, Proof},
};
use anyrig_config::{CLOCKS, Config};
use anyrig_inventory::view::Span;
use anyrig_lifecycle::{Lifecycle, Outcome, PATIENCE, Recovered};
use anyrig_provider_contract::Provider;
use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::NodeId,
    money::Usd,
    record::Record,
    words::{Times, left, span},
};
use jiff::{Timestamp, tz::TimeZone};
use schemars::JsonSchema;
use serde::Serialize;

pub(crate) struct Engine {
    pub(crate) home: Home,
    pub(crate) store: Store,
    pub(crate) node: NodeId,
    pub(crate) config: Config,
    zone: TimeZone,
    clock: Box<dyn Clock>,
}

/// What is left of one cap that covers a server, once the server's money is set aside.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub(crate) struct CapLeft {
    /// The account's name in the config, or nothing for all accounts together.
    pub(crate) account: Option<String>,
    pub(crate) span: Span,
    pub(crate) cap: Usd,
    pub(crate) left: Usd,
}

/// A server that an earlier anyrig had left halfway, and what was done about it before the start.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub(crate) struct Settled {
    pub(crate) id: String,
    pub(crate) outcome: Settling,
    /// Why it could not be settled.
    pub(crate) problem: Option<Refusal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Settling {
    /// Its start or its end had stopped halfway. It was ended and is gone.
    Ended,
    /// It had ended by itself, and its record is closed now.
    HadEnded,
    /// It may still cost money. The next start tries again.
    Unsettled,
    /// It is gone and costs nothing. Its key could not be deleted here, and the next start tries again.
    KeyLeft,
}

impl Engine {
    /// Opens the records with this config. The provider has to be open by now, because it may bring the clock.
    pub(crate) fn open(home: Home, config: Config) -> Result<Self, Refusal> {
        let store = Store::open(&home)?;
        Self::with(home, config, store)
    }

    /// For work on a server that runs already. An error in config.toml must not keep a person away from it.
    pub(crate) fn to_look() -> Result<Self, Refusal> {
        let home = Home::open()?;
        let config = Config::read(&home.config(), anyrig_providers::NAMES).unwrap_or_default();
        Self::open(home, config)
    }

    pub(crate) fn with(home: Home, config: Config, store: Store) -> Result<Self, Refusal> {
        Ok(Self {
            node: Node::load(&home)?.id,
            clock: anyrig_providers::clock(home.root()),
            zone: TimeZone::system(),
            home,
            store,
            config,
        })
    }

    pub(crate) fn now(&self) -> Timestamp {
        self.clock.now()
    }

    /// How this person reads a time.
    pub(crate) fn times(&self) -> Times {
        Times {
            zone: self.zone.clone(),
            twelve_hours: self.config.tui.clock == CLOCKS[1],
        }
    }

    pub(crate) fn provider(&self, name: &str, profile: &str) -> Result<Box<dyn Provider>, Refusal> {
        anyrig_providers::open(name, profile, self.home.root())
    }

    pub(crate) fn life<'a>(&'a self, provider: &'a dyn Provider) -> Lifecycle<'a> {
        Lifecycle {
            home: &self.home,
            store: &self.store,
            node: &self.node,
            config: &self.config,
            zone: &self.zone,
            clock: &*self.clock,
            provider,
            patience: PATIENCE,
            limits: LIMITS,
            progress: &|_| {},
        }
    }

    /// The server with this record, to work on.
    pub(crate) fn host<'a>(&'a self, record: &'a Record) -> Host<'a> {
        Host {
            home: &self.home,
            store: &self.store,
            node: &self.node,
            clock: &*self.clock,
            record,
            limits: LIMITS,
        }
    }

    /// Such as "demo ends by itself Fri 25 Dec 2026, 16:30, in 2h 00m".
    pub(crate) fn runs_until(&self, name: &str, end: Timestamp) -> String {
        let left = span(end.duration_since(self.now()));
        format!(
            "{name} ends by itself {}, in {left}",
            self.times().whole(end)
        )
    }

    /// Cleans up what a program that stopped halfway has left, at every provider this version can use and with
    /// every login that a server was started with. It gives back what a person should know of.
    pub(crate) async fn settle(&self) -> Result<Vec<Settled>, Refusal> {
        let mut settled: Vec<Settled> = Vec::new();
        for name in anyrig_providers::NAMES {
            if !anyrig_providers::is_built(name) {
                continue;
            }
            for profile in self.profiles(name)? {
                let provider = self.provider(name, &profile)?;
                settled.extend(self.settle_one(&*provider).await?);
            }
        }
        // Every one of them names what nobody can read, and once is enough.
        let mut seen = BTreeSet::new();
        settled.retain(|one| seen.insert(one.id.clone()));
        Ok(settled)
    }

    /// The logins that the open servers of a provider were started with. Without any there is still one, for
    /// what nobody can read.
    fn profiles(&self, provider: &str) -> Result<BTreeSet<String>, Refusal> {
        let mut profiles = BTreeSet::new();
        for record in self.store.list(true)?.sound {
            if record.server().is_some() && record.account.provider == provider {
                profiles.insert(record.account.profile);
            }
        }
        for id in self.home.proofs()? {
            if let Found::Whole(proof) = Proof::read(&self.home, &id)?
                && proof.provider == provider
            {
                profiles.insert(proof.profile);
            }
        }
        if profiles.is_empty() {
            profiles.insert(String::new());
        }
        Ok(profiles)
    }

    async fn settle_one(&self, provider: &dyn Provider) -> Result<Vec<Settled>, Refusal> {
        let settled = |one: Recovered| {
            let (outcome, problem) = match one.outcome {
                Outcome::Fine | Outcome::Busy => return None,
                Outcome::Ended => (Settling::Ended, None),
                Outcome::HadEnded => (Settling::HadEnded, None),
                Outcome::Unsettled(why) => (Settling::Unsettled, Some(why)),
                Outcome::KeyLeft(why) => (Settling::KeyLeft, Some(why)),
            };
            Some(Settled {
                id: one.id,
                outcome,
                problem,
            })
        };
        let all = self.life(provider).recover().await?;
        Ok(all.into_iter().filter_map(settled).collect())
    }
}

/// Runs the work to its end. Signals are heard on another thread meanwhile.
pub(crate) fn run<T>(work: impl Future<Output = Result<T, Refusal>>) -> Result<T, Refusal> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|e| Refusal::internal(format!("The work could not begin: {e}")))?;
    let result = runtime.block_on(work);
    runtime.shutdown_background();
    result
}

impl Settled {
    /// One line for a person.
    pub(crate) fn text(&self) -> String {
        let id = &self.id;
        match (&self.problem, self.outcome) {
            (Some(why), Settling::KeyLeft) => {
                format!("{}. {}", why.message.trim_end_matches('.'), why.fix)
            }
            (Some(why), _) => format!(
                "server {id} was left halfway, and it may still cost money. {}. To fix it: {}",
                why.message.trim_end_matches('.'),
                why.fix
            ),
            (None, Settling::HadEnded) => format!("server {id} had ended by itself"),
            (None, _) => {
                format!("server {id} was left halfway by an earlier anyrig, and is ended now")
            }
        }
    }
}

impl From<anyrig_caps::Room> for CapLeft {
    fn from(room: anyrig_caps::Room) -> Self {
        Self {
            account: room.account,
            span: room.span.into(),
            cap: room.cap,
            left: room.left,
        }
    }
}

/// What is left of each cap, as facts under one name.
pub(crate) fn caps(caps: &[CapLeft]) -> impl Iterator<Item = (&'static str, String)> {
    let name = |at| if at == 0 { "Left after it" } else { "" };
    caps.iter()
        .enumerate()
        .map(move |(at, cap)| (name(at), cap.text()))
}

impl CapLeft {
    /// Such as "$19.28 of $20.00 for the last 24 hours, over all accounts together".
    fn text(&self) -> String {
        let span = match self.span {
            Span::Day => "the last 24 hours",
            Span::Month => "this month",
        };
        let whose = self.account.as_ref().map_or_else(
            || "over all accounts together".to_owned(),
            |name| format!("on account {name}"),
        );
        format!("{} of {} for {span}, {whose}", left(self.left), self.cap)
    }
}
