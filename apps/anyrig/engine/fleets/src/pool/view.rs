//! What there is to see of a pool.

use std::collections::BTreeMap;

use anyrig_actions::Engine;
use anyrig_caps::{Book, with_keys};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    server::{Capacity, ServerState},
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use anyrig_store::{Store, refused};

use crate::{
    kept,
    pool::{Pool, PoolState, ending, left, taken},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PoolView {
    /// Nothing for a pool that stands in the config and was never turned on.
    pub id: Option<RecordId>,
    pub name: String,
    pub state: PoolState,
    /// Why it starts nothing now.
    pub why: Option<String>,
    pub account: Option<String>,
    pub region: Option<String>,
    /// Nothing before the pool was turned on with a need, because the type is chosen then.
    pub server_type: Option<String>,
    pub capacity: Capacity,
    /// How many should wait.
    pub wanted: u32,
    pub ready: u32,
    /// Being started for it now.
    pub starting: u32,
    /// Given out and still open.
    pub in_use: u32,
    /// How long nobody may ask before it rests, as the config says it.
    pub idle: String,
    pub open: Option<String>,
    /// The most dollars in 24 hours.
    pub day: Option<Usd>,
    /// Spent in the last 24 hours, for waiting and for working. Nothing when it cannot be told.
    pub spent: Option<Usd>,
    /// The part of it that went for waiting.
    pub spent_waiting: Option<Usd>,
    /// What the servers that wait cost an hour now.
    pub price_per_hour: Usd,
    pub waiting: Vec<WaitingView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct WaitingView {
    pub id: RecordId,
    pub name: String,
    pub is_ready: bool,
    #[schemars(with = "Option<String>")]
    pub proved_end: Option<Timestamp>,
}

/// Every pool of the config and every one that is still on, by their names.
pub fn all(engine: &Engine) -> Result<(Vec<PoolView>, Vec<Refusal>), Refusal> {
    let (pools, unread) = kept::list::<Pool>(&engine.store, true)?;
    let mut views = BTreeMap::new();
    for pool in &pools {
        views.insert(pool.name.clone(), view(engine, pool)?);
    }
    for (name, its) in &engine.config.pools {
        views
            .entry(name.clone())
            .or_insert_with(|| described(name, its, engine));
    }
    let unread = unread.iter().map(|one| one.refusal("pool")).collect();
    Ok((views.into_values().collect(), unread))
}

/// The one with this name.
pub fn one(engine: &Engine, name: &str) -> Result<PoolView, Refusal> {
    match kept::find::<Pool>(&engine.store, name) {
        Ok(pool) => view(engine, &pool),
        Err(_) if engine.config.pools.contains_key(name) => {
            Ok(described(name, &engine.config.pools[name], engine))
        }
        Err(why) => Err(why),
    }
}

/// A pool that is off.
fn described(name: &str, its: &anyrig_config::Pool, engine: &Engine) -> PoolView {
    let account = its.account.clone();
    PoolView {
        id: None,
        name: name.to_owned(),
        state: PoolState::Off,
        why: None,
        account: account.or_else(|| engine.config.defaults.account.clone()),
        region: its.region.clone(),
        server_type: its.server_type.clone(),
        capacity: if its.spot {
            Capacity::Spot
        } else {
            Capacity::OnDemand
        },
        wanted: its.ready,
        ready: 0,
        starting: 0,
        in_use: 0,
        idle: its.idle.clone(),
        open: its.open.clone(),
        day: its.day,
        spent: None,
        spent_waiting: None,
        price_per_hour: Usd::ZERO,
        waiting: Vec::new(),
    }
}

fn view(engine: &Engine, pool: &Pool) -> Result<PoolView, Refusal> {
    let records = engine.store.list(false)?;
    let now = engine.now();
    let taken = taken(&engine.store)?;
    let untaken = pool.untaken(&records, &taken);
    let is_ready = |record: &anyrig_types::record::Record| left(record, now).is_some();
    let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
    let starting = untaken.iter().filter(|record| {
        let state = record.server().map(|server| server.state);
        matches!(state, Some(ServerState::Wanted | ServerState::Pending))
    });
    let ending = ending(&engine.store)?;
    let is_given = |id: &str| taken.contains(id) && !ending.contains(id);
    let in_use = with_keys(&records, pool.keys())
        .filter(|record| record.is_open() && is_given(record.id.as_str()));
    let price_per_hour = anyrig_caps::sum(
        untaken
            .iter()
            .filter_map(|record| Some(record.server()?.price_per_hour)),
    )?;
    let (spent, spent_waiting) = spent(engine, pool, &records)?;
    Ok(PoolView {
        id: Some(pool.id.clone()),
        name: pool.name.clone(),
        state: pool.state,
        why: pool.why.clone(),
        account: Some(pool.account.clone()),
        region: Some(pool.region.clone()),
        server_type: Some(pool.server_type.clone()),
        capacity: pool.capacity,
        wanted: pool.settings.ready,
        ready: count(untaken.iter().filter(|record| is_ready(record)).count()),
        starting: count(starting.count()),
        in_use: count(in_use.count()),
        idle: pool.settings.idle.clone(),
        open: pool.settings.open.clone(),
        day: Some(pool.day),
        spent,
        spent_waiting,
        price_per_hour,
        waiting: untaken
            .iter()
            .map(|record| WaitingView {
                id: record.id.clone(),
                name: record.name.clone(),
                is_ready: is_ready(record),
                proved_end: record.server().and_then(|server| server.proved_end),
            })
            .collect(),
    })
}

/// What the pool spent in the last 24 hours, and the part of it that went for waiting. Both come from the same
/// book as the caps.
fn spent(
    engine: &Engine,
    pool: &Pool,
    records: &anyrig_store::Records,
) -> Result<(Option<Usd>, Option<Usd>), Refusal> {
    let mut lost = engine.home.proofs()?;
    lost.retain(|id| !records.know(id));
    let now = engine.now();
    let book = Book::open(records, &lost, &engine.config, now, engine.zone())?;
    let shared = pool.shared();
    let sum = book.sum_of(&shared)?;
    if sum.is_unsure {
        return Ok((None, None));
    }
    let since = now - SignedDuration::from_hours(24);
    let given = given_out_at(&engine.store)?;
    let waiting = with_keys(records, pool.keys()).filter_map(|record| {
        let until = given.get(record.id.as_str()).copied();
        let cost = book.server(&record.id)?.cost?;
        Some(cost.between(since, until.unwrap_or(Timestamp::MAX)))
    });
    Ok((Some(sum.used), Some(anyrig_caps::sum(waiting)?)))
}

/// When each server was given out.
fn given_out_at(store: &Store) -> Result<BTreeMap<String, Timestamp>, Refusal> {
    let read = || -> rusqlite::Result<Vec<(String, i64)>> {
        let mut query = store
            .tables()
            .prepare("SELECT server, at FROM pool_taken")?;
        query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    };
    let rows = read().map_err(|e| refused("could not be read", &e))?;
    let at = |(server, at)| Some((server, Timestamp::from_millisecond(at).ok()?));
    Ok(rows.into_iter().filter_map(at).collect())
}

/// The pools of this computer, as every screen and every program gets them.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Listed {
    #[schemars(with = "String")]
    pub read_at: Timestamp,
    pub pools: Vec<PoolView>,
    /// The ones that cannot be read. Their servers still end by themselves.
    pub problems: Vec<Refusal>,
}

pub fn listed(engine: &Engine) -> Result<Listed, Refusal> {
    let (pools, problems) = all(engine)?;
    Ok(Listed {
        read_at: engine.now(),
        pools,
        problems,
    })
}
