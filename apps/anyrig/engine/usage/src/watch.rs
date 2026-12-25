//! Looks at the servers that run. It opens a connection over ssh, to a rented server that this computer started,
//! whose proof is here and whose end is proved, or to one of the person's own. It asks no provider, and a server that
//! only its provider leads to is never looked at. The commands and copies whose anyrig died are closed on the way,
//! because one that stays open would call its server busy for ever.

use std::time::Duration;

use anyrig_access::{Load, Looker, settle_copies, settle_runs};
use anyrig_actions::{Engine, Providers};
use anyrig_base::{
    home::Home,
    lock::Lock,
    proof::{Found, Proof},
};
use anyrig_provider_contract::names::nameless;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{Body, Record},
    words::plain,
};
use jiff::{SignedDuration, Timestamp};
use tokio::{task::JoinSet, time::timeout};

use crate::{runs, thin};

/// So many servers at once, because each look is a program of its own on this computer.
const AT_ONCE: usize = 8;
/// One that says nothing holds up no other for longer than this.
const LIMIT: Duration = Duration::from_secs(10);
/// A look that is younger than this is as good as a new one.
const YOUNG: SignedDuration = SignedDuration::from_secs(50);
/// After so many failures in a row it is only tried this often.
const PATIENCE: u32 = 3;
const SELDOM: SignedDuration = SignedDuration::from_mins(10);
/// So many characters of a reason are kept. A part of it can be what the server said.
const WORDS: usize = 300;

/// Which servers to look at. None is looked at while samples of a run come from it.
#[derive(Clone, Copy, Debug)]
pub enum Which<'a> {
    /// Every rented one whose turn it is. Nobody goes to a person's own server without being asked.
    Due,
    /// This one, when it is its turn.
    DueOf(&'a RecordId),
    /// This one, on which a command has just ended.
    EndOn(&'a RecordId),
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

/// One round of the background service, right after it has compared the servers with their providers. It looks at
/// every server whose turn it is, sums up the runs that ended, and deletes what is old. Without the person's leave to
/// watch it only does the last.
///
/// It runs on the thread that calls it, until it is done.
pub fn round(providers: Providers, home: &Home) -> Result<(), Refusal> {
    let engine = Engine::to_look(providers, home.clone())?;
    if !engine.config.usage.watch {
        return thin::when_due(&engine.store, idle_for(&engine), engine.now());
    }
    anyrig_actions::run(async { look(&engine, Which::Due).await.map(drop) })?;
    tidy(&engine)
}

/// Sums up the runs that ended, and deletes what is old. Whoever takes looks calls this too, because a person who
/// only uses the command line may have no service that does it.
pub fn tidy(engine: &Engine) -> Result<(), Refusal> {
    runs::settle(&engine.store, engine.now())?;
    thin::when_due(&engine.store, idle_for(engine), engine.now())
}

/// How long a server has to do nothing, as this person set it.
pub fn idle_for(engine: &Engine) -> SignedDuration {
    SignedDuration::from_mins(engine.config.usage.idle_minutes.into())
}

impl Which<'_> {
    fn means(self, record: &Record) -> bool {
        match self {
            Self::Due => record.server().is_some(),
            Self::All => record.server().is_some() || record.own_server().is_some(),
            Self::DueOf(id) | Self::EndOn(id) => record.id == *id,
            Self::These(ids) => ids.contains(&record.id),
        }
    }
}

/// Looks at these servers, some at once, and keeps what they say. That one gives no answer is kept too.
pub async fn look(engine: &Engine, which: Which<'_>) -> Result<Vec<Looked>, Refusal> {
    let records = engine.store.list(true)?.sound;
    let is_by_turn = matches!(which, Which::Due | Which::DueOf(_));
    let mut waiting = Vec::new();
    let mut done = Vec::new();
    for record in records.iter().filter(|record| which.means(record)) {
        match way_to(engine, record) {
            Ok(looker) => {
                let is_its_turn = !is_by_turn || is_due(engine, &record.id)?;
                if is_its_turn && !is_sampled(engine, &record.id, &records)? {
                    waiting.push((record.id.clone(), looker));
                }
            }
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
            && let Some((id, looker)) = waiting.next()
        {
            looks.spawn(ask(looker, id));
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
            Err(why) => change
                .no_answer(&server, now, &short(&why.message))
                .map(drop),
        })?;
        let came = match look {
            Ok(_) => Came::Seen,
            Err(_) => Came::Silent,
        };
        done.push(Looked { server, came });
    }
    Ok(done)
}

/// As it may be kept, and shown on a page: without the names of the account.
fn short(why: &str) -> String {
    plain(&nameless(why)).chars().take(WORDS).collect()
}

async fn ask(looker: Looker, server: RecordId) -> (RecordId, Result<Load, Refusal>) {
    let load = timeout(LIMIT, looker.load()).await.unwrap_or_else(|_| {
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

/// The way to look at it. A rented one needs its proof here, because without that nobody knows whose it is.
fn way_to(engine: &Engine, record: &Record) -> Result<Looker, Refusal> {
    let looker = engine.host(record).to_look()?;
    if record.own_server().is_some() {
        return Ok(looker);
    }
    match Proof::read(&engine.home, &record.id)? {
        Found::Whole(_) => Ok(looker),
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

/// Whether samples of a run come from it right now. They say more than a look, and no moment is kept twice.
fn is_sampled(engine: &Engine, server: &RecordId, open: &[Record]) -> Result<bool, Refusal> {
    for record in open {
        if let Body::Run(run) = &record.body
            && run.server == *server
            && run.sampled.is_some()
            && Lock::is_held(&engine.home.lock(record.id.as_str()))?
        {
            return Ok(true);
        }
    }
    Ok(false)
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
