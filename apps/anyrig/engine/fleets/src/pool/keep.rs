//! One look at a pool: it is filled up under its limit, or its waiting servers end.

use anyrig_actions::{Engine, end::together};
use anyrig_base::{lock::Lock, steps};
use anyrig_caps::with_keys;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    words::span,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    kept,
    many::{self, Order, Stops, all_read, config_of, end_one},
    money,
    pool::{LEAST_LEFT, Pool, PoolState, Taker, claim, ending, left, taken},
};

/// After so many fills in a row that failed the pool rests, so a provider that refuses everything hears of it
/// three times an hour and no more.
const MOST_FAILED: u32 = 3;
const REST: SignedDuration = SignedDuration::from_hours(1);
/// The caps count an hour for each server at least, so ending a waiting one sooner gives nothing back.
const PAID: SignedDuration = SignedDuration::from_hours(1);

/// Why the servers that wait are not kept now.
enum Not {
    /// They end, whatever was paid for them.
    AtOnce(String),
    /// They end once the hour that was paid is over.
    OncePaid(String),
}

/// Does what is next for this pool. Nothing when another program is at work on it.
pub async fn look(engine: &Engine, id: &RecordId, stops: &Stops) -> Result<Option<Pool>, Refusal> {
    let Some(_lock) = Lock::try_take(&engine.home.lock(id.as_str()))? else {
        return Ok(None);
    };
    let mut pool: Pool = kept::get(&engine.store, id)?;
    if pool.state == PoolState::Off {
        return Ok(Some(pool));
    }
    let ended = if pool.state == PoolState::TurningOff {
        let ended = turn_off(engine, &pool).await;
        match &ended {
            Ok(()) => pool.state = PoolState::Off,
            Err(why) => pool.why = Some(why.message.clone()),
        }
        ended
    } else {
        let now = engine.now();
        let not = why_not(engine, &pool)?;
        let ended = end_waiting(engine, &pool, |record| match &not {
            None => false,
            Some(Not::AtOnce(_)) => true,
            Some(Not::OncePaid(_)) => {
                let since = record.server().and_then(|server| server.started_at);
                since.is_none_or(|since| now.duration_since(since) >= PAID)
            }
        })
        .await;
        let why = match not {
            Some(Not::AtOnce(why) | Not::OncePaid(why)) => Some(why),
            None => fill(engine, &mut pool, stops)
                .await
                .err()
                .map(|why| why.message),
        };
        // A server that could not be ended still costs money, so that is said first.
        pool.why = ended.as_ref().err().map(|why| why.message.clone()).or(why);
        ended
    };
    pool.save(engine)?;
    ended.map(|()| Some(pool))
}

/// Ends every server that waits. The pool is off only when each of them is gone, and when no record is left that
/// may be one of them and cannot be read.
async fn turn_off(engine: &Engine, pool: &Pool) -> Result<(), Refusal> {
    end_waiting(engine, pool, |_| true).await?;
    all_read(&engine.store.list(false)?, &pool.shared().whose)
}

/// Whether the pool may keep servers at this moment.
fn why_not(engine: &Engine, pool: &Pool) -> Result<Option<Not>, Refusal> {
    let now = engine.now();
    if let Some(Some((from, to))) = pool.settings.open() {
        let time = now.to_zoned_datetime(engine.zone().clone()).time();
        let is_open = if from < to {
            from <= time && time < to
        } else {
            time >= from || time < to
        };
        if !is_open {
            let open = pool.settings.open.as_deref().unwrap_or_default();
            return Ok(Some(Not::AtOnce(format!("It keeps servers only {open}"))));
        }
    }
    if let Some(idle) = pool.settings.idle()
        && now.duration_since(pool.used_at) >= idle
    {
        return Ok(Some(Not::OncePaid(format!(
            "Nobody asked for a server in {}, so it rests until somebody does",
            span(idle)
        ))));
    }
    let sum = money::sum(engine, &pool.shared())?;
    if sum.used >= pool.day {
        return Ok(Some(Not::AtOnce(format!(
            "It has spent its {} for the last 24 hours",
            pool.day
        ))));
    }
    Ok(None)
}

/// Ends the servers that wait and that `goes` names, and once more each one whose end did not succeed before.
/// Each is taken out of the pool first, so nobody gets a server that is just being ended. It gives the first end
/// that failed, and that one never keeps the others from theirs.
async fn end_waiting(
    engine: &Engine,
    pool: &Pool,
    goes: impl Fn(&Record) -> bool,
) -> Result<(), Refusal> {
    let records = engine.store.list(false)?;
    let now = engine.now();
    let before = ending(&engine.store)?;
    let mut all: Vec<&Record> = with_keys(&records, pool.keys())
        .filter(|record| record.is_open() && before.contains(record.id.as_str()))
        .collect();
    for record in pool.untaken(&records, &taken(&engine.store)?) {
        let is_ours = goes(record)
            && engine
                .store
                .write(|change| claim(change, &record.id, &pool.id, Taker::TheEnd, now))?;
        if is_ours {
            all.push(record);
        }
    }
    let ends = all.into_iter().map(|record| end_one(engine, record));
    let ends = together(ends.collect()).await;
    // A key that is left costs nothing, and the next start deletes it.
    let mut failed = ends.into_iter().filter_map(Result::err);
    failed
        .find(|why| why.cause != Cause::KeyLeft)
        .map_or(Ok(()), Err)
}

/// Starts as many servers as are missing.
async fn fill(engine: &Engine, pool: &mut Pool, stops: &Stops) -> Result<(), Refusal> {
    let now = engine.now();
    agreed(engine, pool)?;
    if let Some(until) = pool.rests_until.filter(|until| *until > now) {
        return Err(rests(&format!(
            "{MOST_FAILED} tries in a row failed, so it tries again in {}",
            span(until.duration_since(now))
        )));
    }
    pool.rests_until = None;
    let records = engine.store.list(false)?;
    let taken = taken(&engine.store)?;
    let ready = pool.untaken(&records, &taken).into_iter();
    let ready = ready.filter(|record| counts(record, now)).count();
    let missing = (pool.settings.ready as usize).saturating_sub(ready);
    if missing == 0 || stops.is_asked() {
        return Ok(());
    }
    let shared = pool.shared();
    let config = config_of(engine, None, None)?;
    let order = Order {
        provider: &pool.provider,
        profile: &pool.profile,
        config: &config,
        shared: Some(&shared),
        goes_on: &|| pool.is_agreed(engine),
    };
    let first = anyrig_caps::with_keys(&records, pool.keys()).count() + 1;
    let requests: Vec<_> = (first..first + missing)
        .map(|number| pool.request(number))
        .collect();
    let results = many::start(engine, &order, &requests, stops).await?;
    steps::reached("pool.filled");
    let Some(why) = results.into_iter().find_map(Result::err) else {
        pool.failed = 0;
        return Ok(());
    };
    // Without room nothing was tried at the provider, and room comes back by itself.
    if !matches!(why.cause, Cause::CapReached | Cause::Stopped) {
        pool.failed += 1;
    }
    if pool.failed >= MOST_FAILED {
        pool.failed = 0;
        pool.rests_until = now.checked_add(REST).ok();
    }
    Err(why)
}

/// Whether this server counts as one that waits. One that is just being started by another program does, or two
/// programs would fill the same place.
fn counts(record: &Record, now: Timestamp) -> bool {
    let is_starting = record
        .server()
        .is_some_and(|server| server.proved_end.is_none());
    is_starting || left(record, now).is_some_and(|left| left >= LEAST_LEFT)
}

/// Refuses to start anything that the person has not agreed to: another number, type, limit or account than
/// those that they saw.
fn agreed(engine: &Engine, pool: &Pool) -> Result<(), Refusal> {
    let changed = |what: &str| {
        rests(&format!(
            "{what} in config.toml since it was turned on, so it starts nothing new. To agree to that: anyrig \
             pools on {}",
            pool.name
        ))
    };
    match engine.config.pools.get(&pool.name) {
        None => return Err(changed("It is gone")),
        Some(now) if *now != pool.settings => return Err(changed("It has changed")),
        Some(_) => {}
    }
    let its = engine.config.accounts.get(&pool.account);
    if its.is_none_or(|its| its.provider != pool.provider || its.profile != pool.profile) {
        return Err(changed("Its account has changed"));
    }
    Ok(())
}

fn rests(why: &str) -> Refusal {
    Refusal::new(Cause::Stopped, why, "See it: anyrig pools")
}

impl Pool {
    fn request(&self, number: usize) -> anyrig_lifecycle::Request {
        let time = SignedDuration::from_hours(self.settings.hours.into());
        anyrig_lifecycle::Request {
            name: format!("{}-ready-{number}", self.name),
            description: String::new(),
            project: None,
            labels: [("pool".to_owned(), self.name.clone())].into(),
            profile: self.profile.clone(),
            server_type: self.server_type.clone(),
            region: self.region.clone(),
            capacity: self.capacity,
            time,
            // A price that rose since the person saw it is refused, because nobody is there to ask.
            max_usd: self.price_per_hour.per_hour_for(time),
            key: Some(format!("{}{number}", self.keys())),
        }
    }
}
