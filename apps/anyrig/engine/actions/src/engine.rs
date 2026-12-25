//! What work on a server needs: the home's records, the config, the clock and the provider.

use std::{path::Path, time::Duration};

use anyrig_access::{Host, LIMITS, Route};
use anyrig_base::{clock::Clock, home::Home, node::Node};
use anyrig_config::{Account, CLOCKS, Config};
use anyrig_lifecycle::{Lifecycle, PATIENCE};
use anyrig_provider_contract::Provider;
use anyrig_storage::Keeping;
use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::NodeId,
    record::Record,
    words::{Times, span},
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

use crate::own;

/// Opens a provider by its name, with this login and for this home. The third is the file of the person's own OAuth
/// client, where the config names one.
pub type Opener = fn(&str, &str, Option<&Path>, &Home) -> Result<Box<dyn Provider>, Refusal>;

/// The providers of this program, the clock that goes with them and the service that watches their servers. The
/// program hands them in, because the engine names no provider and starts no program.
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
    pub open: Opener,
    /// The rights that a login needs there and no more, as that provider takes them.
    pub policy: fn(&str) -> Option<&'static str>,
    pub clock: fn(&Path) -> Box<dyn Clock>,
    /// How long one of them may take to say how a server stands.
    pub answer: Duration,
    /// Makes sure that the background service of this home runs. A failure is no error, because no end depends
    /// on that service.
    pub wake: fn(&Home),
}

impl Providers {
    /// Opens the provider of this account.
    pub fn of(&self, account: &Account, home: &Home) -> Result<Box<dyn Provider>, Refusal> {
        let client = account.client();
        (self.open)(&account.provider, &account.profile, client.as_deref(), home)
    }
}

pub struct Engine {
    pub home: Home,
    pub store: Store,
    pub node: NodeId,
    pub config: Config,
    pub(crate) providers: Providers,
    pub(crate) zone: TimeZone,
    clock: Box<dyn Clock>,
}

impl Engine {
    /// Opens the records with this config. The provider has to be open by now, because it may bring the clock.
    pub fn open(providers: Providers, home: Home, config: Config) -> Result<Self, Refusal> {
        let store = Store::open(&home)?;
        Self::with(providers, home, config, store)
    }

    /// For work on a server that runs already. An error in config.toml must not keep a person away from it.
    pub fn to_look(providers: Providers, home: Home) -> Result<Self, Refusal> {
        let config = Config::to_look(&home.config(), providers.names);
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

    /// The same home and records under another config, such as the one of the project that a piece of work belongs
    /// to.
    pub fn under(&self, config: Config) -> Result<Self, Refusal> {
        Self::open(self.providers, self.home.clone(), config)
    }

    pub(crate) fn clock(&self) -> &dyn Clock {
        &*self.clock
    }

    pub fn now(&self) -> Timestamp {
        self.clock.now()
    }

    pub async fn sleep(&self, time: SignedDuration) {
        self.clock.sleep(time).await;
    }

    /// Where a cap's month begins.
    pub const fn zone(&self) -> &TimeZone {
        &self.zone
    }

    /// How this person reads a time.
    pub fn times(&self) -> Times {
        Times {
            zone: self.zone.clone(),
            twelve_hours: self.config.tui.clock == CLOCKS[1],
        }
    }

    pub fn title<'n>(&self, provider: &'n str) -> &'n str {
        (self.providers.title)(provider)
    }

    /// Opens the provider that a record names. How to reach its login says the config of now, as far as the account
    /// is still there.
    pub fn provider(&self, name: &str, profile: &str) -> Result<Box<dyn Provider>, Refusal> {
        if let Some((_, account)) = self.config.account_of(name, profile) {
            return self.providers.of(account, &self.home);
        }
        (self.providers.open)(name, profile, None, &self.home)
    }

    /// The refusal of work whose connection broke, with the true reason when the provider took the server back
    /// meanwhile. A spot server can go in the middle of a command, and only its provider knows that.
    pub async fn or_taken_back(&self, record: &Record, why: Refusal) -> Refusal {
        let account = &record.account;
        match self.provider(&account.provider, &account.profile) {
            Ok(provider) => self.life(&*provider).or_taken_back(record, why).await,
            Err(_) => why,
        }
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
        self.watch();
        Host {
            home: &self.home,
            store: &self.store,
            node: &self.node,
            clock: &*self.clock,
            record,
            limits: LIMITS,
            route: match record.own_server() {
                Some(_) => Route::own(own::entry(self, record)),
                None => {
                    let account = &record.account;
                    Route::rented(|| self.provider(&account.provider, &account.profile))
                }
            },
        }
    }

    /// Asks the provider where ssh answers on this server now, before work on it, when its machines can get another
    /// address. Without an answer the one from before stays, because it may still be right.
    ///
    /// One of the person's own servers has no provider, and its address stands in config.toml. One without ssh has
    /// no address that is kept here: its provider is asked for the way each time that something goes there.
    pub fn find_again(&self, record: &Record) {
        let _: Result<(), Refusal> = run(async {
            self.look_for_address(record).await;
            Ok(())
        });
    }

    /// The same for one that is busy with other things meanwhile.
    pub(crate) async fn look_for_address(&self, record: &Record) {
        let server = record.server().filter(|server| !server.is_linked);
        let Some(id) = server.and_then(|server| server.provider_id.as_ref()) else {
            return;
        };
        let account = &record.account;
        let Ok(provider) = self.provider(&account.provider, &account.profile) else {
            return;
        };
        if provider.address_moves() {
            let _ = self.life(&*provider).find_again(&record.id, id).await;
        }
    }

    /// Makes sure that the background service of this home runs.
    pub fn wake(&self) {
        (self.providers.wake)(&self.home);
    }

    /// How long a provider may take to say how a server stands.
    pub const fn answer(&self) -> Duration {
        self.providers.answer
    }

    /// The providers of this program, for a choice between them.
    pub const fn providers(&self) -> Providers {
        self.providers
    }

    /// The names of the providers that the config may use.
    pub const fn names(&self) -> &'static [&'static str] {
        self.providers.names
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
