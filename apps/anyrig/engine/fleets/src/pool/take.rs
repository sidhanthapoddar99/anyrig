//! Giving a waiting server to whoever asks.

use anyrig_access::{Access, LIMITS};
use anyrig_actions::Engine;
use anyrig_base::steps;
use anyrig_lifecycle::HandOver;
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    kept,
    many::end_one,
    pool::{LEAST_LEFT, Pool, PoolState, Taker, claim, give_up, left, taken, taken_with},
};

/// What somebody asks a pool for.
#[derive(Clone, Debug)]
pub struct Ask {
    /// What the server is called from then on.
    pub to: HandOver,
    /// Asking again with the same key gives the same server back.
    pub key: Option<String>,
}

/// A server that was given out.
#[derive(Clone, Debug)]
pub struct Taken {
    pub record: Record,
    /// An earlier request with the same key has it already.
    pub is_reused: bool,
}

/// Takes the waiting server with the most time left, once ssh works on it. Nothing when none is ready. Then an
/// ordinary start is the way, and it is for the caller to say so.
///
/// It never starts a server, and it sets no money aside. More time is an extension like any other: see [`later`].
pub async fn take(engine: &Engine, name: &str, ask: &Ask) -> Result<Option<Taken>, Refusal> {
    let pool: Pool = kept::find(&engine.store, name)?;
    if pool.state != PoolState::On {
        return Err(Refusal::new(
            Cause::NotFound,
            format!("Pool {name} is off"),
            format!("Turn it on: anyrig pools on {name}. Or start a server without it: anyrig up"),
        ));
    }
    // Asking keeps the pool awake, also when nothing is ready.
    let now = engine.now();
    engine.store.write(|change| {
        let mut pool: Pool = kept::get_in(change, &pool.id)?;
        pool.used_at = now;
        kept::put(change, &pool)
    })?;
    loop {
        let records = engine.store.list(false)?;
        let now = engine.now();
        if let Some(key) = &ask.key {
            if let Some(record) = taken_with(engine.store.tables(), &records, key)? {
                return Ok(Some(Taken {
                    record,
                    is_reused: true,
                }));
            }
            // An ordinary start has it, and gives it back when it is asked again.
            if records.sound.iter().any(|record| holds(record, key)) {
                return Ok(None);
            }
        }
        let waiting = pool.untaken(&records, &taken(&engine.store)?);
        let best = waiting
            .into_iter()
            .filter_map(|record| Some((left(record, now)?, record)))
            .filter(|(left, _)| *left >= LEAST_LEFT)
            .max_by_key(|(left, _)| *left);
        let Some((_, record)) = best else {
            return Ok(None);
        };
        let provider = engine.provider(&pool.provider, &pool.profile)?;
        let life = engine.life(&*provider);
        let handed = life.hand_over(&record.id, &ask.to, |change| {
            let key = ask.key.as_deref();
            // Asked twice at the same moment, the second one finds here what the first one took.
            let has_one = match key {
                Some(key) => taken_with(change.tables(), &change.list(true)?, key)?.is_some(),
                None => false,
            };
            if !has_one && claim(change, &record.id, &pool.id, Taker::Somebody(key), now)? {
                return Ok(());
            }
            Err(Refusal::new(
                Cause::Busy,
                "Somebody else took that server",
                "Ask again",
            ))
        });
        let record = match handed {
            Ok(record) => record,
            // Somebody else was faster, or it has just ended. The next one may do.
            Err(why) if matches!(why.cause, Cause::Busy | Cause::NotHealthy) => {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                continue;
            }
            Err(why) => return Err(why),
        };
        steps::reached("pool.taken");
        if Access::new(&engine.home, &record.id, LIMITS)
            .answers()
            .await
            .is_err()
        {
            // Nobody could work on it, so it only costs money. When its end fails too, that is said, and the
            // pool goes on with it.
            engine.store.write(|change| give_up(change, &record.id))?;
            end_one(engine, &record).await?;
            continue;
        }
        return Ok(Some(Taken {
            record,
            is_reused: false,
        }));
    }
}

/// The end that gives a server so much time from now. Nothing when it has that already. It adds to what is set
/// aside, so whoever asked has to see the numbers and agree before the server gets it.
pub fn later(
    engine: &Engine,
    record: &Record,
    time: SignedDuration,
) -> Result<Option<Timestamp>, Refusal> {
    let has = left(record, engine.now()).unwrap_or_default();
    // A minute less is no reason to change an end that is proved.
    if time <= has + SignedDuration::from_mins(1) {
        return Ok(None);
    }
    let end = engine.now().checked_add(time);
    end.map(Some)
        .map_err(|_| Refusal::new(Cause::Usage, "That time is too long", "Give fewer hours"))
}

/// Whether this open server was started with that key.
fn holds(record: &Record, key: &str) -> bool {
    let its = record.server().and_then(|server| server.request.as_ref());
    record.is_open() && its.is_some_and(|its| its.key == key)
}
