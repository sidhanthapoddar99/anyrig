//! Servers that are started ahead, so that work begins in seconds.
//!
//! The person describes a pool in their own config and turns it on once, with its most dollars a day. The
//! numbers that they agreed to stand in the record. When the config says something else later, the pool keeps
//! what it has and starts nothing until somebody turns it on again.
//!
//! A server that was given out never comes back into its pool, because the next one would find the files and
//! the programs of the one before.

mod keep;
mod take;
mod view;
mod words;

use std::collections::BTreeSet;

use anyrig_actions::{
    Asking, Engine,
    choose::{Kind, Wish},
    frame::Tries,
    kept::find::to_start_from,
    start::{How, Rental, Wanted},
};
use anyrig_base::random;
use anyrig_caps::with_keys;
use anyrig_catalog::need::Need;
use anyrig_config::Pool as Settings;
use anyrig_lifecycle::Size;
use anyrig_store::{Change, Records, Shared, Store, refused};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::What,
    money::Usd,
    record::Record,
    server::ServerState,
};
use jiff::{SignedDuration, Timestamp};
use rusqlite::params;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Agreed, Looked,
    table::{self, Thing},
};

pub use keep::look;
pub use take::{Ask, Taken, later, take};
pub use view::{Listed, PoolView, WaitingView, listed, one};
pub use words::PlanView;

/// A server with less time left is not given out any more. It ends by itself, and a new one takes its place.
pub(crate) const LEAST_LEFT: SignedDuration = SignedDuration::from_mins(15);

/// A pool that somebody turned on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pool {
    pub id: RecordId,
    pub name: String,
    /// What the config said when the person agreed.
    pub settings: Settings,
    pub agreed: Agreed,
    /// The kind of server that the person saw. A later one may be another one inside of what they agreed to.
    pub first: Kind,
    /// The most that an hour of one costs, by what they saw.
    pub price_per_hour: Usd,
    pub day: Usd,
    /// It turns itself off then, whatever else happens.
    pub end: Timestamp,
    /// When a person said yes to these numbers. A look that began before a new yes knows only the old ones.
    pub agreed_at: Timestamp,
    pub state: PoolState,
    /// When somebody last asked for a server, or turned it on.
    pub used_at: Timestamp,
    /// How the last fills went. After some in a row that gave none it starts nothing until somebody turns it on again.
    pub tries: Tries,
    /// Why nothing is started, for people.
    pub why: Option<String>,
    pub created_at: Timestamp,
    pub changed_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PoolState {
    On,
    /// The servers that wait are being ended. Those in use go on.
    TurningOff,
    Off,
}

impl PoolState {
    pub const fn word(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::TurningOff => "turning off",
            Self::Off => "off",
        }
    }
}

impl Thing for Pool {
    const KIND: &'static str = "pool";
    const LIST: &'static str = "anyrig pools";

    fn id(&self) -> &RecordId {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn is_open(&self) -> bool {
        self.state != PoolState::Off
    }

    fn changed_at(&self) -> Timestamp {
        self.changed_at
    }

    fn limit(&self) -> Option<Shared> {
        Some(self.shared())
    }
}

impl Pool {
    /// What the request key of each of its servers begins with. It stays when a server is given out, so the
    /// pool's own limit goes on counting it.
    pub(crate) fn keys(&self) -> String {
        format!("pool:{}:", self.id)
    }

    pub(crate) fn shared(&self) -> Shared {
        Shared {
            whose: format!("pool {}", self.name),
            keys: self.keys(),
            most: self.day,
            since: None,
        }
    }

    /// Its servers that nobody has taken, oldest first, whatever their state.
    pub(crate) fn untaken<'a>(
        &self,
        records: &'a Records,
        taken: &BTreeSet<String>,
    ) -> Vec<&'a Record> {
        with_keys(records, self.keys())
            .filter(|record| record.is_open() && !taken.contains(record.id.as_str()))
            .collect()
    }

    /// Writes down what this look found, and takes over everything else as it stands there now. Somebody may
    /// have turned the pool on or off or asked for a server meanwhile, and all of that stands.
    pub(crate) fn save(&mut self, engine: &Engine) -> Result<(), Refusal> {
        let now = engine.now();
        *self = engine.store.write(|change| {
            let mut there: Self = table::get_in(change, &self.id)?;
            if there.agreed_at == self.agreed_at && there.state == self.state {
                there.tries.clone_from(&self.tries);
                there.why.clone_from(&self.why);
            }
            if self.state == PoolState::TurningOff && there.state == PoolState::On {
                // This look found its end. A new yes meanwhile has another one.
                if there.agreed_at == self.agreed_at {
                    (there.state, there.why) = (PoolState::TurningOff, self.why.clone());
                }
            }
            // Only a look closes a pool, and only one that nobody has turned on again.
            if self.state == PoolState::Off && there.state == PoolState::TurningOff {
                (there.state, there.why) = (PoolState::Off, None);
            }
            there.changed_at = now;
            table::put(change, &there)?;
            Ok(there)
        })?;
        Ok(())
    }

    /// Whether the yes that this look began with still stands.
    pub(crate) fn is_agreed(&self, engine: &Engine) -> Result<bool, Refusal> {
        let there: Self = table::get(&engine.store, &self.id)?;
        Ok(there.state == PoolState::On && there.agreed_at == self.agreed_at)
    }
}

/// How long a server of this record has left. Nothing when it takes no work.
pub(crate) fn left(record: &Record, now: Timestamp) -> Option<SignedDuration> {
    let server = record.server()?;
    let end = server
        .proved_end
        .filter(|_| server.state == ServerState::Proved)?;
    Some(end.duration_since(now)).filter(SignedDuration::is_positive)
}

/// The servers of every pool that were given out, or that are being ended.
pub(crate) fn taken(store: &Store) -> Result<BTreeSet<String>, Refusal> {
    servers(store, "SELECT server FROM pool_taken")
}

/// Those of them that nobody gets, because their pool ends them.
pub(crate) fn ending(store: &Store) -> Result<BTreeSet<String>, Refusal> {
    servers(store, "SELECT server FROM pool_taken WHERE ends = 1")
}

fn servers(store: &Store, which: &str) -> Result<BTreeSet<String>, Refusal> {
    let read = || -> rusqlite::Result<BTreeSet<String>> {
        let mut query = store.tables().prepare(which)?;
        query.query_map([], |row| row.get(0))?.collect()
    };
    read().map_err(|e| refused("could not be read", &e))
}

/// Who takes a server out of its pool.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Taker<'t> {
    /// Somebody who asked for one, with the key of the request.
    Somebody(Option<&'t str>),
    /// Nobody. The pool ends it.
    TheEnd,
}

/// Takes a server out of its pool. Of two that ask at once only one gets it. False when somebody has it.
pub(crate) fn claim(
    change: &Change<'_>,
    server: &RecordId,
    pool: &RecordId,
    taker: Taker<'_>,
    now: Timestamp,
) -> Result<bool, Refusal> {
    let (request, ends) = match taker {
        Taker::Somebody(request) => (request, false),
        Taker::TheEnd => (None, true),
    };
    let rows = change
        .tables()
        .execute(
            "INSERT INTO pool_taken (server, pool, request, at, ends) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (server) DO NOTHING",
            params![
                server.as_str(),
                pool.as_str(),
                request,
                now.as_millisecond(),
                ends
            ],
        )
        .map_err(|e| refused("could not take a server out of its pool", &e))?;
    Ok(rows == 1)
}

/// Takes a server back from the request that got it, so that its pool ends it.
pub(crate) fn give_up(change: &Change<'_>, server: &RecordId) -> Result<(), Refusal> {
    change
        .tables()
        .execute(
            "UPDATE pool_taken SET ends = 1, request = NULL WHERE server = ?1",
            [server.as_str()],
        )
        .map_err(|e| refused("could not note the end of a server", &e))?;
    Ok(())
}

/// The open server that a request with this key took before.
pub(crate) fn taken_with(
    tables: &rusqlite::Connection,
    records: &Records,
    request: &str,
) -> Result<Option<Record>, Refusal> {
    let read = || -> rusqlite::Result<Vec<String>> {
        let mut query = tables.prepare("SELECT server FROM pool_taken WHERE request = ?1")?;
        query.query_map([request], |row| row.get(0))?.collect()
    };
    let servers = read().map_err(|e| refused("could not be read", &e))?;
    let its = |record: &&Record| record.is_open() && servers.contains(&record.id.to_string());
    Ok(records.sound.iter().find(its).cloned())
}

/// What the config says about this pool now.
fn described<'e>(engine: &'e Engine, name: &str) -> Result<&'e Settings, Refusal> {
    engine.config.pools.get(name).ok_or_else(|| {
        let names: Vec<_> = engine.config.pools.keys().map(String::as_str).collect();
        let fix = if names.is_empty() {
            format!(
                "Describe one first: a table [pools.{name}] with type, ready and day. See how: anyrig pools \
                 --help"
            )
        } else {
            format!("Use one of: {}", names.join(", "))
        };
        Refusal::new(
            Cause::NotFound,
            format!("config.toml has no pool called {name}"),
            fix,
        )
    })
}

/// What turning a pool on would do.
#[derive(Clone, Debug)]
pub struct Plan {
    pub pool: Pool,
    /// The servers that would start now.
    pub first: Rental,
}

/// What turning the pool on would do. It writes nothing, and asks the provider only for its prices.
pub async fn plan(engine: &Engine, name: &str) -> Result<Plan, Refusal> {
    let settings = described(engine, name)?.clone();
    // A pool belongs to the person, so no project file has a word in it, and none pays for it.
    if let Some(project) = &engine.config.project {
        return Err(Refusal::new(
            Cause::Project,
            format!(
                "A pool belongs to no project, and the project file {} is in force here",
                project.file
            ),
            "Turn it on from a folder outside that project",
        ));
    }
    let day = settings
        .day
        .ok_or_else(|| Refusal::internal("A pool has no limit"))?;
    let now = engine.now();
    let too_long =
        |_: jiff::Error| Refusal::new(Cause::Usage, "That time is too long", "Give fewer days");
    let days = SignedDuration::from_hours(24 * i64::from(settings.days));
    let end = now.checked_add(days).map_err(too_long)?;
    let (wish, wanted) = asks(engine, name, &settings)?;
    let looked = Looked::find(engine, wish, wanted).await?;
    let most = looked.most()?;
    if most > day {
        return Err(Refusal::new(
            Cause::CapReached,
            format!(
                "The servers that wait could cost {most} together, and the pool may spend {day} in 24 hours"
            ),
            format!(
                "Lower pools.{name}.hours or pools.{name}.ready, or raise pools.{name}.day in config.toml"
            ),
        ));
    }
    let price = looked.plan.first().map(|one| one.price_per_hour);
    let pool = Pool {
        id: random::record_id(now)?,
        name: name.to_owned(),
        settings,
        price_per_hour: price.ok_or_else(|| Refusal::internal("A plan has no server"))?,
        agreed: looked.agreed,
        first: looked.first,
        day,
        end,
        agreed_at: now,
        state: PoolState::On,
        used_at: now,
        tries: Tries::default(),
        why: None,
        created_at: now,
        changed_at: now,
    };
    Ok(Plan {
        pool,
        first: looked.plan,
    })
}

/// The request for its servers, as a person would ask for the same number of them.
fn asks(engine: &Engine, name: &str, its: &Settings) -> Result<(Wish, Wanted), Refusal> {
    let need = its.need.as_ref().map(|need| need.parse::<Need>());
    let need = need.transpose().map_err(|why| {
        Refusal::new(
            Cause::Config,
            format!("`pools.{name}.need` in config.toml cannot be used: {why}"),
            "Correct that line",
        )
    })?;
    let from = its.image.as_ref();
    let from = from.map(|image| to_start_from(engine, What::Image, image));
    let from = from.transpose()?.map(|image| image.id);
    let time = Some(SignedDuration::from_hours(its.hours.into()));
    let size = Some(Size {
        count: its.ready,
        at_least: its.ready,
    });
    let how = if its.spot { How::Spot } else { How::OnDemand };
    let wanted = Wanted {
        account: its.account.clone(),
        server_type: its.server_type.clone(),
        region: its.region.clone(),
        how,
        time,
        name: Some(format!("{name}-ready")),
        labels: vec![("pool".to_owned(), name.to_owned())],
        size,
        from: from.clone(),
        ..Wanted::default()
    };
    let wish = Wish {
        need,
        server_type: its.server_type.clone(),
        account: its.account.clone(),
        region: its.region.clone(),
        near: None,
        capacity: how.allowed(),
        time,
        traffic_out_gib: None,
        sends: Vec::new(),
        among: None,
        but: Vec::new(),
        max_usd: None,
        key: None,
        size,
        asking: Asking::WhenOld,
        from,
        more: String::new(),
    };
    Ok((wish, wanted))
}

/// Turns the pool on with what the person saw. One that is on already takes the new numbers and keeps its
/// servers, because the person has just agreed to them.
pub fn turn_on(engine: &Engine, plan: &Plan) -> Result<Pool, Refusal> {
    let now = engine.now();
    let (open, _) = table::list::<Pool>(&engine.store, true)?;
    let plan = &plan.pool;
    let mut pool = plan.clone();
    if let Some(old) = open.into_iter().find(|one| one.name == plan.name) {
        (pool.id, pool.created_at) = (old.id, old.created_at);
    }
    (pool.agreed_at, pool.used_at, pool.changed_at) = (now, now, now);
    engine.store.write(|change| table::put(change, &pool))?;
    Ok(pool)
}

/// Turns the pool off. The next look ends the servers that wait, and leaves those in use alone.
pub fn turn_off(engine: &Engine, word: &str) -> Result<Pool, Refusal> {
    let id = table::find::<Pool>(&engine.store, word)?.id;
    let now = engine.now();
    engine.store.write(|change| {
        let mut pool: Pool = table::get_in(change, &id)?;
        if pool.state == PoolState::On {
            pool.state = PoolState::TurningOff;
            pool.why = None;
            pool.changed_at = now;
            table::put(change, &pool)?;
        }
        Ok(pool)
    })
}
