//! Looks at the servers that run. It opens a connection only to a server that this computer started, whose
//! proof is here and whose end is proved, and it asks no provider. The commands and copies whose anyrig died are
//! closed on the way, because one that stays open would call its server busy for ever.

use std::time::Duration;

use anyrig_access::{Access, LIMITS, Load, settle_copies, settle_runs};
use anyrig_actions::{Engine, Providers};
use anyrig_base::{
    home::Home,
    proof::{Found, Proof},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};
use jiff::{SignedDuration, Timestamp};
use tokio::{task::JoinSet, time::timeout};

use crate::{runs, thin};

/// How often a watcher goes round.
pub const EVERY: Duration = Duration::from_secs(60);
/// So many servers at once, because each look is a program of its own on this computer.
const AT_ONCE: usize = 8;
/// One that says nothing holds up no other for longer than this.
const LIMIT: Duration = Duration::from_secs(10);
/// A look that is younger than this is as good as a new one.
const YOUNG: SignedDuration = SignedDuration::from_secs(50);
/// After so many failures in a row it is only tried this often.
const PATIENCE: u32 = 3;
const SELDOM: SignedDuration = SignedDuration::from_mins(10);

/// Which servers to look at.
#[derive(Clone, Copy, Debug)]
pub enum Which<'a> {
    /// Every one whose turn it is.
    Due,
    /// This one, when it is its turn.
    DueOf(&'a RecordId),
    /// Every open one, now.
    All,
    /// These, now. One of them that must not be looked at gets a refusal.
    These(&'a [RecordId]),
}

/// What came of the look at one server.
#[derive(Debug)]
pub struct Looked {
    pub server: RecordId,
    pub came: Came,
}

#[derive(Debug)]
pub enum Came {
    /// It answered, and its look is kept.
    Seen,
    /// It gave no answer that can be read, and that is kept too.
    Silent,
    /// It must not be looked at, for this reason, and nothing connected to it.
    Refused(Refusal),
}

/// One round of a watcher, for this home: it looks at every server whose turn it is, sums up the runs that
/// ended, and puts old looks together. It does nothing when the person switched that off.
///
/// It runs on the thread that calls it, until it is done.
pub fn round(providers: Providers, home: &Home) -> Result<(), Refusal> {
    let engine = Engine::to_look(providers, home.clone())?;
    if !engine.config.usage.watch {
        return Ok(());
    }
    anyrig_actions::run(async { look(&engine, Which::Due).await.map(drop) })?;
    tidy(&engine)
}

/// Sums up the runs that ended, and puts old looks together. Whoever takes looks calls this too, because a person
/// who only uses the command line has no watcher that does it.
pub fn tidy(engine: &Engine) -> Result<(), Refusal> {
    runs::settle(&engine.store, engine.now())?;
    thin::when_due(&engine.store, idle_for(engine), engine.now())
}

/// How long a server has to do nothing, as this person set it.
pub fn idle_for(engine: &Engine) -> SignedDuration {
    SignedDuration::from_mins(engine.config.usage.idle_minutes.into())
}

/// Looks at these servers, some at once, and keeps what they say. That one gives no answer is kept too.
pub async fn look(engine: &Engine, which: Which<'_>) -> Result<Vec<Looked>, Refusal> {
    let records = engine.store.list(true)?.sound;
    let is_by_turn = matches!(which, Which::Due | Which::DueOf(_));
    let mut waiting = Vec::new();
    let mut done = Vec::new();
    for record in records.iter().filter(|record| record.server().is_some()) {
        let is_asked = match which {
            Which::These(ids) => ids.contains(&record.id),
            Which::DueOf(id) => record.id == *id,
            Which::All | Which::Due => true,
        };
        if !is_asked {
            continue;
        }
        match may_look(engine, record) {
            Ok(()) if !is_by_turn || is_due(engine, &record.id)? => {
                waiting.push(record.id.clone());
            }
            Ok(()) => {}
            // Nobody asked for this one, and why it stands so is told where its state is.
            Err(_) if !matches!(which, Which::These(_)) => {}
            Err(why) => done.push(Looked {
                server: record.id.clone(),
                came: Came::Refused(why),
            }),
        }
    }
    if waiting.is_empty() {
        return Ok(done);
    }
    let (home, store, node) = (&engine.home, &engine.store, &engine.node);
    settle_runs(home, store, node, engine.now())?;
    settle_copies(home, store, node, engine.now())?;
    let mut looks = JoinSet::new();
    let mut waiting = waiting.into_iter();
    loop {
        while looks.len() < AT_ONCE
            && let Some(id) = waiting.next()
        {
            looks.spawn(ask(Access::new(&engine.home, &id, LIMITS), id));
        }
        let Some(answer) = looks.join_next().await else {
            break;
        };
        let (server, load) =
            answer.map_err(|e| Refusal::internal(format!("A look at a server broke off: {e}")))?;
        let now = engine.now();
        let look = load.and_then(|load| load.read(now));
        engine.store.write(|change| match &look {
            Ok(look) => change.add_look(&server, look),
            Err(why) => change.no_answer(&server, now, &why.message).map(drop),
        })?;
        let came = match look {
            Ok(_) => Came::Seen,
            Err(_) => Came::Silent,
        };
        done.push(Looked { server, came });
    }
    Ok(done)
}

async fn ask(access: Access, server: RecordId) -> (RecordId, Result<Load, Refusal>) {
    let load = timeout(LIMIT, access.load()).await.unwrap_or_else(|_| {
        Err(Refusal::new(
            Cause::NoConnection,
            format!(
                "Server {server} did not say within {} seconds how busy it is",
                LIMIT.as_secs()
            ),
            "Look again in a moment",
        ))
    });
    (server, load)
}

/// Only a server with its proof here, which ends by itself and has not ended.
fn may_look(engine: &Engine, record: &Record) -> Result<(), Refusal> {
    engine.host(record).end()?;
    match Proof::read(&engine.home, &record.id)? {
        Found::Whole(_) => Ok(()),
        Found::Unreadable | Found::Missing => Err(Refusal::new(
            Cause::NotHealthy,
            format!(
                "The proof of server {} is not here or cannot be read, so nothing connects to it",
                record.id
            ),
            "See what is wrong: anyrig status",
        )),
    }
}

/// Whether its turn has come.
fn is_due(engine: &Engine, server: &RecordId) -> Result<bool, Refusal> {
    let now = engine.now();
    let is_young = |at: Timestamp| now.duration_since(at).abs() < YOUNG;
    if let Some(silence) = engine.store.silence(server)? {
        let wait = if silence.times >= PATIENCE {
            SELDOM
        } else {
            YOUNG
        };
        return Ok(now.duration_since(silence.last).abs() >= wait);
    }
    let last = engine.store.last_look(server)?;
    Ok(last.is_none_or(|look| !is_young(look.at)))
}
