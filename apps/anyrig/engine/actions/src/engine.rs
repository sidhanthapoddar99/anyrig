//! What work on a server needs: the home's records, the config, the clock and the provider.

use std::{collections::BTreeSet, path::Path};

use anyrig_access::{Host, LIMITS};
use anyrig_base::{
    clock::Clock,
    home::Home,
    kept_proof::{FoundKept, KeptProof},
    node::Node,
    proof::{Found, Proof},
};
use anyrig_config::{CLOCKS, Config};
use anyrig_lifecycle::{Lifecycle, Outcome, PATIENCE, Recovered};
use anyrig_provider_contract::Provider;
use anyrig_storage::Keeping;
use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::NodeId,
    record::Record,
    words::{Times, span},
};
use jiff::{Timestamp, tz::TimeZone};
use schemars::JsonSchema;
use serde::Serialize;

/// Opens a provider by its name, for the home at this path.
pub type Open = fn(&str, &str, &Path) -> Result<Box<dyn Provider>, Refusal>;

/// The providers of this program and the clock that goes with them. The program hands them in, because the
/// engine names none.
#[derive(Clone, Copy, Debug)]
pub struct Providers {
    /// The names that an account in config.toml may use.
    pub names: &'static [&'static str],
    /// What people call the one with this name.
    pub title: fn(&str) -> &str,
    /// Whether this version can use the one with this name.
    pub is_built: fn(&str) -> bool,
    /// Whether a person has started and ended a server there with anyrig, on a real account.
    pub is_tried: fn(&str) -> bool,
    /// Opens the one with this name and this login, for the home in this folder.
    pub open: Open,
    /// The rights that a login needs there and no more, as that provider takes them.
    pub policy: fn(&str) -> Option<&'static str>,
    pub clock: fn(&Path) -> Box<dyn Clock>,
}

pub struct Engine {
    pub home: Home,
    pub store: Store,
    pub node: NodeId,
    pub config: Config,
    providers: Providers,
    zone: TimeZone,
    clock: Box<dyn Clock>,
}

/// A server that an earlier anyrig had left halfway, and what was done about it before the start.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Settled {
    pub id: String,
    /// What it is, when it is no server: a bucket, a snapshot, an image, or something kept that nobody can read.
    pub kept: Option<&'static str>,
    pub outcome: Settling,
    /// Why it could not be settled.
    pub problem: Option<Refusal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Settling {
    /// Its start or its end had stopped halfway, or it never became something that can be used. It is gone.
    Ended,
    /// It had ended by itself, and its record is closed now.
    HadEnded,
    /// It may still cost money. The next start tries again.
    Unsettled,
    /// The date of something that is kept had passed, and it is deleted.
    PastItsDate,
    /// It is gone and costs nothing. Its key could not be deleted here, and the next start tries again.
    KeyLeft,
}

impl Engine {
    /// Opens the records with this config. The provider has to be open by now, because it may bring the clock.
    pub fn open(providers: Providers, home: Home, config: Config) -> Result<Self, Refusal> {
        let store = Store::open(&home)?;
        Self::with(providers, home, config, store)
    }

    /// For work on a server that runs already. An error in config.toml must not keep a person away from it.
    pub fn to_look(providers: Providers, home: Home) -> Result<Self, Refusal> {
        let config = Config::read(&home.config(), providers.names).unwrap_or_default();
        Self::open(providers, home, config)
    }

    /// With this store, which is an empty one when the database cannot be read.
    pub fn with(
        providers: Providers,
        home: Home,
        config: Config,
        store: Store,
    ) -> Result<Self, Refusal> {
        Ok(Self {
            node: Node::load(&home)?.id,
            clock: (providers.clock)(home.root()),
            zone: TimeZone::system(),
            providers,
            home,
            store,
            config,
        })
    }

    pub fn now(&self) -> Timestamp {
        self.clock.now()
    }

    /// How this person reads a time.
    pub fn times(&self) -> Times {
        Times {
            zone: self.zone.clone(),
            twelve_hours: self.config.tui.clock == CLOCKS[1],
        }
    }

    pub fn provider(&self, name: &str, profile: &str) -> Result<Box<dyn Provider>, Refusal> {
        (self.providers.open)(name, profile, self.home.root())
    }

    pub fn life<'a>(&'a self, provider: &'a dyn Provider) -> Lifecycle<'a> {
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

    /// The same for what is kept without a server.
    pub fn keeping<'a>(&'a self, provider: &'a dyn Provider) -> Keeping<'a> {
        Keeping {
            home: &self.home,
            store: &self.store,
            node: &self.node,
            config: &self.config,
            zone: &self.zone,
            clock: &*self.clock,
            provider,
        }
    }

    /// The server with this record, to work on.
    pub fn host<'a>(&'a self, record: &'a Record) -> Host<'a> {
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
    pub fn runs_until(&self, name: &str, end: Timestamp) -> String {
        format!("{name} ends by itself {}", self.view().when(end))
    }

    pub(crate) fn view(&self) -> View {
        View {
            times: self.times(),
            now: self.now(),
        }
    }

    /// Cleans up what a program that stopped halfway has left, at every provider this version can use and with
    /// every login that a server was started with. It gives back what a person should know of.
    pub async fn settle(&self) -> Result<Vec<Settled>, Refusal> {
        let mut settled: Vec<Settled> = Vec::new();
        for name in self.providers.names {
            if !(self.providers.is_built)(name) {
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
            let costs = record.server().is_some() || record.kept().is_some();
            if costs && record.account.provider == provider {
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
        for id in self.home.kept_proofs()? {
            if let FoundKept::Whole(proof) = KeptProof::read(&self.home, &id)?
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
                kept: None,
                outcome,
                problem,
            })
        };
        let all = self.life(provider).recover().await?;
        let mut all: Vec<_> = all.into_iter().filter_map(settled).collect();
        let kept = self.keeping(provider).recover().await?;
        all.extend(kept.into_iter().filter_map(crate::kept::settled));
        Ok(all)
    }
}

/// Runs the work to its end. Signals are heard on another thread meanwhile.
pub fn run<T, E: From<Refusal>>(work: impl Future<Output = Result<T, E>>) -> Result<T, E> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|e| Refusal::internal(format!("The work could not begin: {e}")))?;
    let result = runtime.block_on(work);
    runtime.shutdown_background();
    result
}

/// What only the words for a person need, next to an answer.
#[derive(Clone, Debug)]
pub(crate) struct View {
    times: Times,
    now: Timestamp,
}

impl View {
    /// Such as "Fri 25 Dec 2026, 16:30, in 2h 00m".
    pub(crate) fn when(&self, end: Timestamp) -> String {
        let left = span(end.duration_since(self.now));
        format!("{}, in {left}", self.times.whole(end))
    }

    /// Such as "2h 00m".
    pub(crate) fn left(&self, end: Timestamp) -> String {
        span(end.duration_since(self.now))
    }
}

impl Settled {
    /// One line for a person.
    pub fn text(&self) -> String {
        let id = &self.id;
        let word = self.kept.unwrap_or("server");
        match (&self.problem, self.outcome) {
            (Some(why), Settling::KeyLeft | Settling::Ended) => {
                format!("{}. {}", why.message.trim_end_matches('.'), why.fix)
            }
            (Some(why), _) => format!(
                "{word} {id} was left halfway, and it may still cost money. {}. To fix it: {}",
                why.message.trim_end_matches('.'),
                why.fix
            ),
            (None, Settling::HadEnded) => format!("{word} {id} had ended by itself"),
            (None, Settling::PastItsDate) => {
                format!("{word} {id} was past its date, and is deleted now")
            }
            (None, _) if self.kept.is_some() => {
                format!("{word} {id} is gone, and costs nothing any more")
            }
            (None, _) => {
                format!("server {id} was left halfway by an earlier anyrig, and is ended now")
            }
        }
    }
}
