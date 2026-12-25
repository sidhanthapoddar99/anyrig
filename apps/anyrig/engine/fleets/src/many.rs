//! Several starts of one kind at once, and a way to stop all of them.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

use anyrig_actions::{Engine, end::together, project::is_as_seen};
use anyrig_config::{Config, Place, Project};
use anyrig_lifecycle::{Lifecycle, Request, Started, Stop};
use anyrig_store::{Records, Shared};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};

/// How many starts are at work at once. Each one asks the provider many times, and a provider that is asked too
/// often refuses all of them.
const AT_ONCE: usize = 10;

/// Tells every start under way to stop, from any thread. A start that comes later stops before it begins.
#[derive(Debug, Default)]
pub struct Stops {
    under_way: Mutex<Vec<Arc<Stop>>>,
    is_asked: AtomicBool,
}

impl Stops {
    /// Asks for it. False when it was asked for already.
    pub fn ask(&self) -> bool {
        let is_new = !self.is_asked.swap(true, Ordering::SeqCst);
        for stop in &*self.all() {
            stop.ask();
        }
        is_new
    }

    pub fn is_asked(&self) -> bool {
        self.is_asked.load(Ordering::SeqCst)
    }

    /// The servers that the starts under way wrote down.
    pub fn servers(&self) -> Vec<RecordId> {
        let all = self.all();
        all.iter()
            .filter_map(|stop| stop.server().cloned())
            .collect()
    }

    /// This start is over, so nobody needs to stop it any more.
    fn is_over(&self, stop: &Arc<Stop>) {
        self.all().retain(|one| !Arc::ptr_eq(one, stop));
    }

    fn all(&self) -> std::sync::MutexGuard<'_, Vec<Arc<Stop>>> {
        self.under_way
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn one(&self) -> Arc<Stop> {
        let stop = Arc::new(Stop::default());
        self.all().push(stop.clone());
        // Asked for between the two steps, it would otherwise never hear of it.
        if self.is_asked() {
            stop.ask();
        }
        stop
    }
}

/// What several starts have in common.
pub(crate) struct Order<'o> {
    pub(crate) provider: &'o str,
    pub(crate) profile: &'o str,
    /// The person's config, with the project file that was in force when they said yes.
    pub(crate) config: &'o Config,
    pub(crate) shared: Option<&'o Shared>,
    /// Whether the yes to these starts still stands. Another program or a page may have ended it meanwhile, and
    /// only the record says so here.
    pub(crate) goes_on: &'o dyn Fn() -> Result<bool, Refusal>,
}

/// Starts all of them, and gives each result in its place.
pub(crate) async fn start(
    engine: &Engine,
    order: &Order<'_>,
    requests: &[Request],
    stops: &Stops,
) -> Result<Vec<Result<Started, Refusal>>, Refusal> {
    let provider = engine.provider(order.provider, order.profile)?;
    let life = Lifecycle {
        config: order.config,
        ..engine.life(&*provider)
    };
    let mut all = Vec::new();
    for some in requests.chunks(AT_ONCE) {
        let stopped = match (order.goes_on)() {
            Ok(true) => None,
            Ok(false) => Some(no_more()),
            Err(why) => Some(why),
        };
        if let Some(why) = stopped {
            all.extend(some.iter().map(|_| Err(why.clone())));
            continue;
        }
        let starts = some.iter().map(|request| {
            let (life, stop) = (&life, stops.one());
            async move {
                let started = life.start_within(request, &stop, order.shared).await;
                stops.is_over(&stop);
                started
            }
        });
        all.extend(together(starts.collect()).await);
    }
    Ok(all)
}

fn no_more() -> Refusal {
    Refusal::new(
        Cause::Stopped,
        "Somebody changed or ended it meanwhile, so nothing more is started",
        "See how it stands now",
    )
}

/// Refuses while the record of an open server cannot be read, because that server may be one of these. It costs
/// money until it is gone, and nobody would look for it any more.
pub(crate) fn all_read(records: &Records, whose: &str) -> Result<(), Refusal> {
    let mut damaged = records.damaged.iter();
    let Some(one) = damaged.find(|one| one.open && one.may_be_a_server()) else {
        return Ok(());
    };
    Err(Refusal::new(
        Cause::RecordDamaged,
        format!(
            "The record of server {} cannot be read, and it may belong to {whose}",
            one.id
        ),
        format!("End that server first: anyrig down {}", one.id),
    ))
}

/// Ends one server that a pool or a model has. When that fails it still ends at its own proved end, and the list
/// of the servers shows it until then.
pub(crate) async fn end_one(engine: &Engine, record: &Record) -> Result<(), Refusal> {
    let account = &record.account;
    let provider = engine.provider(&account.provider, &account.profile)?;
    engine.life(&*provider).end(&record.id).await.map(|_| ())
}

/// The person's config as it is now, with the project file that was in force when they said yes.
///
/// A project file only ever allows less, so work that was started under one goes on under it, also from another
/// folder. When the file has changed or is gone, nobody has agreed to what it says now, and nothing new starts.
pub(crate) fn config_of(
    engine: &Engine,
    project: Option<&Project>,
    folder: Option<&str>,
) -> Result<Config, Refusal> {
    let mut config = Config::read(&engine.home.config(), engine.names())?;
    if let (Some(seen), Some(folder)) = (project, folder) {
        let place = Place::at(folder.into(), std::env::home_dir());
        let now = place.read(engine.names())?;
        is_as_seen(now.as_ref(), Some(seen))?;
        config.project = now;
    }
    Ok(config)
}
