//! One look at a pool: it is filled up under its limit, or its waiting servers end.

use anyrig_actions::Engine;
use anyrig_base::{lock::Lock, steps, stop::Asked, together::together};
use anyrig_caps::with_keys;
use anyrig_lifecycle::{SHORTEST, Size};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    words::{count, span},
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    agreed::{Order, all_read, end_one, sum},
    pool::{LEAST_LEFT, Pool, PoolState, Taker, claim, ending, left, taken},
    table,
};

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
pub async fn look(engine: &Engine, id: &RecordId, asked: &Asked) -> Result<Option<Pool>, Refusal> {
    let Some(_lock) = Lock::try_take(&engine.home.lock(id.as_str()))? else {
        return Ok(None);
    };
    let mut pool: Pool = table::get(&engine.store, id)?;
    if pool.state == PoolState::Off {
        return Ok(Some(pool));
    }
    if pool.state == PoolState::On && engine.now() >= pool.end {
        pool.state = PoolState::TurningOff;
        pool.why = Some("Its last day is over".to_owned());
        pool.save(engine)?;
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
            None => {
                let filled = fill(engine, &mut pool, asked).await;
                filled.err().map(|why| why.message)
            }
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
    if sum(engine, &pool.shared())?.used >= pool.day {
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
    if !all.is_empty() {
        steps::reached("pool.ending");
    }
    let ends = all.into_iter().map(|record| end_one(engine, record));
    let ends = together(ends.collect()).await;
    ends.into_iter().find_map(Result::err).map_or(Ok(()), Err)
}

/// Starts as many servers as are missing, all of them by one choice.
async fn fill(engine: &Engine, pool: &mut Pool, asked: &Asked) -> Result<(), Refusal> {
    let now = engine.now();
    is_as_agreed(engine, pool)?;
    let records = engine.store.list(false)?;
    let ready = pool.untaken(&records, &taken(&engine.store)?).into_iter();
    let ready = ready.filter(|record| counts(record, now)).count();
    let ready = u32::try_from(ready).unwrap_or(u32::MAX);
    let missing = pool.settings.ready.saturating_sub(ready);
    if missing == 0 || asked.times() > 0 {
        return Ok(());
    }
    if pool.tries.are_over() {
        return Err(rests(&format!(
            "{} in a row gave none, so it starts nothing more. To try again: anyrig pools on {}",
            count(pool.tries.failed as usize, "start"),
            pool.name
        )));
    }
    if pool.tries.waits(now) {
        let why = pool.why.clone();
        return Err(rests(why.as_deref().unwrap_or("The last start gave none")));
    }
    let time = SignedDuration::from_hours(pool.settings.hours.into());
    let time = time.min(pool.end.duration_since(now));
    if time < SHORTEST {
        return Err(rests(
            "It starts nothing more, because it turns off within the hour",
        ));
    }
    let shared = pool.shared();
    // One that nobody can read may be one of those that wait.
    all_read(&records, &shared.whose)?;
    if !pool.is_agreed(engine)? {
        return Ok(());
    }
    steps::reached("pool.filling");
    let number = with_keys(&records, pool.keys()).count() + 1;
    let used = sum(engine, &shared)?;
    let order = Order {
        what: &shared.whose,
        stop: format!("anyrig pools off {}", pool.name),
        name: &format!("{}-ready-{number}", pool.name),
        key: format!("{}{number}", pool.keys()),
        time,
        max_usd: Some(pool.day.less(used.all())),
        // One of them is better than none.
        size: Some(Size {
            count: missing,
            at_least: 1,
        }),
        place: None,
        shared: Some(shared.clone()),
        there: None,
        but: &pool.tries.not_there.clone(),
    };
    let started = pool.agreed.start(engine, order, asked).await;
    steps::reached("pool.filled");
    match started {
        Ok(started) => {
            pool.tries.worked();
            let failed = started.failed.into_iter().map(|one| one.why);
            let why = failed.chain(started.why_not_all).next();
            why.map_or(Ok(()), Err)
        }
        Err(not_up) => {
            // Without room nothing was tried at the provider, and room comes back by itself.
            if not_up.is_a_no() {
                let there = not_up.there.as_deref().cloned();
                pool.tries.failed(there, engine.now());
            }
            Err(not_up.why)
        }
    }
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
fn is_as_agreed(engine: &Engine, pool: &Pool) -> Result<(), Refusal> {
    let changed = |what: &str| {
        rests(&format!(
            "{what} in config.toml since it was turned on, so it starts nothing new. To agree to that: anyrig \
             pools on {}",
            pool.name
        ))
    };
    match engine.config.pools.get(&pool.name) {
        None => Err(changed("It is gone")),
        Some(now) if *now != pool.settings => Err(changed("It has changed")),
        Some(_) => Ok(()),
    }
}

fn rests(why: &str) -> Refusal {
    Refusal::new(Cause::Stopped, why, "See it: anyrig pools")
}
