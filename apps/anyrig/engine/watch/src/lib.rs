//! The background service: it watches the open servers while no terminal does.
//!
//! No server's end depends on it. Each one ends by itself at its proved end, and every other program finishes
//! what a stopped one has left before it changes anything. This only does the same sooner. So it may be
//! stopped or killed at any moment, and it keeps nothing that a new one does not read from the records.
//!
//! It holds no port. The web page is served by whoever gives it one, as a [`Page`].

mod jobs;
mod line;
mod log;
mod look;
mod plan;
mod state;

use std::{
    collections::BTreeSet,
    fs, io,
    sync::Arc,
    time::{Duration, Instant},
};

use anyrig_actions::{Open, Providers};
use anyrig_base::{
    clock::Clock,
    home::{Home, Mark},
    lock::Lock,
    stop::Asked,
};
use anyrig_jobs::Due;
use anyrig_provider_contract::names::without_names;
use anyrig_types::cause::{Cause, Refusal};
use jiff::{SignedDuration, Timestamp};
use tokio::{
    sync::{mpsc, oneshot},
    time::{sleep, timeout},
};

use crate::{
    jobs::Tended,
    line::Line,
    log::Log,
    look::{Looked, Priced},
};

pub use line::{Ask, OpenPage, Opened, Said, ask};
pub use plan::Rhythm;
pub use state::{Ended, State, What, Work, runs};

/// How long a look that it is in the middle of may go on once it stops. What is left then is finished by the
/// next program, as after a kill.
const LAST_LOOK: Duration = Duration::from_secs(3);

/// The web page that comes with the service.
pub trait Page {
    fn open(&mut self, ask: &OpenPage) -> Result<Opened, Refusal>;

    /// Its address, while it is open.
    fn address(&self) -> Option<String>;

    /// Closes it once nobody has looked at it for this long.
    fn rest(&mut self, after: Duration);

    /// What it does for a person right now, one line each.
    fn is_at_work(&self) -> Vec<String>;

    /// Takes no more work when there is none. A new program may take over then.
    fn is_done(&mut self) -> bool;

    /// Finishes what it does, and closes.
    fn close(&mut self) -> impl Future<Output = ()>;
}

/// Why the service ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// There was nothing left to watch.
    Idle,
    Asked,
    /// Another file stands where its program was.
    Replaced,
    /// Its home is gone, or a newer anyrig has changed the database.
    NotOurs,
}

impl End {
    const fn says(self) -> &'static str {
        match self {
            Self::Idle => "It stopped by itself, because there was nothing left to watch",
            Self::Asked => "It was stopped",
            Self::Replaced => "It restarts on the new version",
            Self::NotOurs => "It stopped, because a newer anyrig uses this home now",
        }
    }
}

/// What the service is made of.
pub struct Service<P> {
    pub home: Home,
    pub providers: Providers,
    pub version: String,
    pub rhythm: Rhythm,
    pub page: P,
    /// Whether another file stands where this program was.
    pub is_replaced: Box<dyn Fn() -> bool>,
}

/// The right to be the one service of a home.
#[derive(Debug)]
pub struct Place(#[expect(dead_code, reason = "it is held and never read")] Lock);

impl Place {
    /// Takes it, when nobody has it.
    pub fn take(home: &Home) -> Result<Option<Self>, Refusal> {
        Ok(Lock::try_take(&home.service_lock())?.map(Self))
    }
}

/// The file that takes what the service prints when it breaks.
pub fn log_file(home: &Home) -> io::Result<fs::File> {
    log::open(&home.service_log())
}

impl<P: Page> Service<P> {
    /// Watches until there is nothing left to watch, or until it is told to stop. The page comes back too.
    pub async fn run(
        self,
        _place: &Place,
        stop: impl Future<Output = ()>,
    ) -> Result<(End, P), Refusal> {
        let (send, mut asks) = mpsc::channel(16);
        let mut line = Some(Line::open(&self.home, send.clone())?);
        let clock = (self.providers.clock)(self.home.root());
        let mut watch = Watch::new(self, clock);
        watch.say("It started");
        tokio::pin!(stop);
        let tick = watch.its.rhythm.tick.unsigned_abs();
        let end = loop {
            tokio::select! {
                () = &mut stop => break End::Asked,
                Some((ask, say)) = asks.recv() => {
                    let is_last = ask == Ask::Stop;
                    let _ = say.send(watch.answer(&ask));
                    if is_last {
                        break End::Asked;
                    }
                }
                () = watch.work.comes() => {}
                () = sleep(tick) => {}
            }
            watch.hears();
            if let Some(end) = watch.goes_on() {
                if end != End::Idle {
                    break end;
                }
                // Nobody can ask from here on. What somebody has begun meanwhile stands in the records by now.
                line = None;
                watch.reads();
                if watch.is_idle() && asks.is_empty() {
                    break end;
                }
                line = Some(Line::open(&watch.its.home, send.clone())?);
            }
        };
        drop(line);
        watch.is_told.ask();
        watch.its.page.close().await;
        watch.work.last(LAST_LOOK).await;
        watch.hears();
        let _ = watch.ends(end);
        Ok((end, watch.its.page))
    }
}

/// What it is in the middle of.
#[derive(Default)]
struct Doing {
    servers: Option<oneshot::Receiver<Result<Looked, Refusal>>>,
    prices: Option<oneshot::Receiver<Result<Priced, Refusal>>>,
    /// The background jobs. It can take minutes, because the next server of a job may start in it, and meanwhile the
    /// servers are looked at as always.
    jobs: Option<oneshot::Receiver<Result<Tended, Refusal>>>,
    /// How busy the servers are. It rides on each look and has no time of its own.
    usage: Option<oneshot::Receiver<Result<(), Refusal>>>,
    looked: Option<Result<Looked, Refusal>>,
    priced: Option<Result<Priced, Refusal>>,
    tended: Option<Result<Tended, Refusal>>,
}

impl Doing {
    /// Done once one of them has something to say.
    async fn comes(&mut self) {
        fn broke<T>(_: oneshot::error::RecvError) -> Result<T, Refusal> {
            Err(Refusal::internal("The work broke off"))
        }
        tokio::select! {
            looked = of(&mut self.servers) => {
                (self.servers, self.looked) = (None, Some(looked.unwrap_or_else(broke)));
            }
            priced = of(&mut self.prices) => {
                (self.prices, self.priced) = (None, Some(priced.unwrap_or_else(broke)));
            }
            tended = of(&mut self.jobs) => {
                (self.jobs, self.tended) = (None, Some(tended.unwrap_or_else(broke)));
            }
            // What went wrong there is told by `anyrig usage`, and nothing that this service watches depends on it.
            _ = of(&mut self.usage) => self.usage = None,
        }
    }

    /// Waits for a look at the servers that is under way.
    async fn last(&mut self, most: Duration) {
        (self.prices, self.usage, self.jobs) = (None, None, None);
        if self.servers.is_some() {
            let _ = timeout(most, self.comes()).await;
        }
    }
}

/// The answer, or nothing for ever when nobody was asked.
async fn of<T>(
    receiver: &mut Option<oneshot::Receiver<T>>,
) -> Result<T, oneshot::error::RecvError> {
    match receiver {
        Some(receiver) => receiver.await,
        None => std::future::pending().await,
    }
}

struct Watch<P> {
    its: Service<P>,
    clock: Box<dyn Clock>,
    log: Log,
    state: State,
    work: Doing,
    /// What is open, or why nobody can tell.
    open: Result<Vec<Open>, Refusal>,
    /// What the last look saw of that.
    seen: BTreeSet<String>,
    /// The background jobs that are open.
    jobs: Vec<Due>,
    /// When it looked at them last, by the same two clocks as below.
    tended: Option<(Timestamp, Instant)>,
    /// What the log says of them already.
    told_of_jobs: BTreeSet<String>,
    /// Told when the service stops, so that a look at a job ends between two steps.
    is_told: Arc<Asked>,
    /// How the home stood when that was read.
    mark: Option<Mark>,
    /// When it looked last, by the clock of the servers and by one that nobody can set.
    last: Option<(Timestamp, Instant)>,
    /// How many looks in a row left something unsettled.
    troubles: u32,
    /// Somebody asked it to look now.
    is_asked: bool,
    prices_at: Instant,
    /// When it last had something to do or was asked for something.
    busy_at: Instant,
}

impl<P: Page> Watch<P> {
    fn new(its: Service<P>, clock: Box<dyn Clock>) -> Self {
        let now = clock.now();
        // Not in the first moments, when whoever has started it asks the provider too.
        let first_prices = its.rhythm.linger / 2;
        let mut state = State::new(&its.version, now);
        state.of(What::Prices).next = Some(now + first_prices);
        Self {
            log: Log::of(&its.home),
            state,
            clock,
            work: Doing::default(),
            open: Ok(Vec::new()),
            seen: BTreeSet::new(),
            jobs: Vec::new(),
            tended: None,
            told_of_jobs: BTreeSet::new(),
            is_told: Arc::new(Asked::default()),
            mark: None,
            last: None,
            troubles: 0,
            is_asked: false,
            prices_at: Instant::now() + first_prices.unsigned_abs(),
            busy_at: Instant::now(),
            its,
        }
    }

    fn say(&mut self, text: &str) {
        self.log.say(self.clock.now(), text);
        self.write();
    }

    fn write(&mut self) {
        self.state.page = self.its.page.address();
        // Without the file a screen shows less, and everything else goes on.
        let _ = self.state.write(&self.its.home);
    }

    fn answer(&mut self, ask: &Ask) -> Result<Said, Refusal> {
        self.busy_at = Instant::now();
        let mut said = Said {
            version: self.its.version.clone(),
            process: std::process::id(),
            waits: Vec::new(),
            page: None,
        };
        match ask {
            Ask::Hello => {}
            Ask::Look => self.is_asked = true,
            Ask::Stop => said.waits = self.its.page.is_at_work(),
            Ask::Page(page) => {
                said.page = Some(self.its.page.open(page)?);
                self.say("The web page is open");
            }
        }
        Ok(said)
    }

    /// The time by which it plans. A clock that somebody sets back would stop everything for that long, so it
    /// never runs slower than real time.
    fn now(&self) -> Timestamp {
        self.now_after(self.last)
    }

    fn now_after(&self, last: Option<(Timestamp, Instant)>) -> Timestamp {
        let by_the_clock = self.clock.now();
        last.map_or(by_the_clock, |(at, real)| {
            let passed = SignedDuration::try_from(real.elapsed()).unwrap_or_default();
            by_the_clock.max(at + passed)
        })
    }

    /// Reads from the records what is open.
    fn reads(&mut self) {
        self.mark = Some(self.its.home.mark());
        self.open = match look::still_open(self.its.providers, &self.its.home) {
            Ok((open, jobs)) => {
                self.jobs = jobs;
                Ok(open)
            }
            Err(why) => Err(why),
        };
        self.plans();
    }

    /// Writes down when it looks again.
    fn plans(&mut self) {
        let next = self.last.map(|(last, _)| {
            let open = self.open.as_deref().unwrap_or_default();
            self.its.rhythm.next(last, open, &self.seen, self.troubles)
        });
        let is_watching = self.open.as_ref().map_or(true, |open| !open.is_empty());
        let next = next.filter(|_| is_watching);
        self.state.of(What::Servers).next = next;
        self.state.of(What::CleanUps).next = next;
        self.state.of(What::Jobs).next = self.jobs_at();
    }

    /// When it looks at the jobs again. Nothing while none is open.
    fn jobs_at(&self) -> Option<Timestamp> {
        let Some((last, _)) = self.tended else {
            return (!self.jobs.is_empty()).then(|| self.clock.now());
        };
        self.its.rhythm.next_for_jobs(last, &self.jobs)
    }

    /// Takes in what came of looking at the jobs.
    fn hears_of_jobs(&mut self) {
        let Some(tended) = self.work.tended.take() else {
            return;
        };
        let now = self.clock.now();
        self.tended = Some((now, Instant::now()));
        let (says, is_well) = match &tended {
            Ok(tended) => (tended.says(), tended.problems().is_empty()),
            Err(why) => (why.message.clone(), false),
        };
        match tended {
            Ok(tended) => {
                let lines: BTreeSet<_> =
                    tended.news().into_iter().chain(tended.problems()).collect();
                // A job that cannot be reached for an hour is one line and not sixty.
                for line in lines.difference(&self.told_of_jobs) {
                    self.log.say(now, line);
                }
                (self.told_of_jobs, self.jobs) = (lines, tended.due);
            }
            Err(_) => self.log.say(now, &says),
        }
        let jobs = self.state.of(What::Jobs);
        (jobs.last, jobs.says, jobs.is_well) = (Some(now), says, is_well);
        self.plans();
        self.write();
    }

    /// Looks at the jobs when that is due. A look at the servers that is under way or due goes first, because it ends
    /// what has to end, and none begins beside another one.
    fn sees_the_jobs(&mut self) {
        let is_free = self.work.jobs.is_none() && self.work.servers.is_none();
        let is_due = self.jobs_at();
        if is_free && is_due.is_some_and(|at| at <= self.now_after(self.tended)) {
            let (providers, home) = (self.its.providers, self.its.home.clone());
            let told = self.is_told.clone();
            let work = move || jobs::tend(providers, &home, &told);
            self.work.jobs = Some(look::beside(work));
        }
    }

    /// Takes in what came of its work.
    fn hears(&mut self) {
        self.hears_of_jobs();
        if let Some(looked) = self.work.looked.take() {
            let now = self.clock.now();
            self.last = Some((now, Instant::now()));
            let (says, is_well) = match &looked {
                Ok(looked) => (looked.says(), looked.problems().is_empty()),
                Err(why) => (without_names(why).message, false),
            };
            self.troubles = if is_well { 0 } else { self.troubles + 1 };
            if let Ok(looked) = looked {
                let finished = looked.finished();
                for line in finished.iter().chain(&looked.problems()) {
                    self.log.say(now, line);
                }
                let clean_ups = self.state.of(What::CleanUps);
                clean_ups.says = match finished.len() {
                    0 if clean_ups.last.is_some() => clean_ups.says.clone(),
                    0 => "Nothing was left halfway".to_owned(),
                    _ => finished.join(". "),
                };
                if !finished.is_empty() {
                    clean_ups.last = Some(now);
                }
                self.seen = looked.open.iter().map(|one| one.id.clone()).collect();
                self.open = Ok(looked.open);
                self.sees_the_use();
            } else {
                self.log.say(now, &says);
            }
            let servers = self.state.of(What::Servers);
            (servers.last, servers.says, servers.is_well) = (Some(now), says, is_well);
            self.plans();
            self.write();
        }
        if let Some(priced) = self.work.priced.take() {
            let now = self.clock.now();
            let (says, is_well) = match &priced {
                Ok(priced) => (priced.says(), priced.problems.is_empty()),
                Err(why) => (without_names(why).message, false),
            };
            if !is_well {
                self.log.say(now, &says);
            }
            let next = now + self.its.rhythm.prices;
            let prices = self.state.of(What::Prices);
            (prices.last, prices.next) = (Some(now), Some(next));
            (prices.says, prices.is_well) = (says, is_well);
            self.write();
        }
    }

    /// Looks how busy the servers are, right after a look that says which of them are still there. It asks no
    /// provider. One that takes longer than until the next look goes on, and none begins beside it. It wakes no
    /// service either, because this one may have been told to stop meanwhile.
    fn sees_the_use(&mut self) {
        if self.work.usage.is_none() {
            let home = self.its.home.clone();
            let providers = Providers {
                wake: |_| {},
                ..self.its.providers
            };
            let round = move || anyrig_usage::watch::round(providers, &home);
            self.work.usage = Some(look::beside(round));
        }
    }

    /// Does what is due, or says why the service ends.
    fn goes_on(&mut self) -> Option<End> {
        let home = &self.its.home;
        if !home.node().exists() {
            return Some(End::NotOurs);
        }
        if self.mark.as_ref() != Some(&home.mark()) {
            self.reads();
        }
        if matches!(&self.open, Err(why) if why.cause == Cause::DatabaseNewer) {
            return Some(End::NotOurs);
        }
        let is_at_rest = self.work.servers.is_none() && self.work.jobs.is_none();
        if (self.its.is_replaced)() && is_at_rest && self.its.page.is_done() {
            return Some(End::Replaced);
        }
        let had_a_page = self.its.page.address().is_some();
        self.its.page.rest(self.its.rhythm.page.unsigned_abs());
        if had_a_page && self.its.page.address().is_none() {
            self.say("The web page is closed, because nobody looked at it any more");
        }
        let (providers, home) = (self.its.providers, self.its.home.clone());
        if self.work.servers.is_none() && self.is_due() {
            self.is_asked = false;
            let home = home.clone();
            self.work.servers = Some(look::beside(move || look::servers(providers, &home)));
        }
        self.sees_the_jobs();
        if self.work.prices.is_none() && self.prices_at <= Instant::now() {
            self.prices_at = Instant::now() + self.its.rhythm.prices.unsigned_abs();
            self.work.prices = Some(look::beside(move || look::prices(providers, &home)));
        }
        if !self.is_idle() {
            self.busy_at = Instant::now();
        }
        let is_over = self.busy_at.elapsed() >= self.its.rhythm.linger.unsigned_abs();
        is_over.then_some(End::Idle)
    }

    /// Whether it is time to look at the servers.
    fn is_due(&self) -> bool {
        let Some((last, _)) = self.last else {
            return true;
        };
        let now = self.now();
        let open = self.open.as_deref().unwrap_or_default();
        if self.is_asked
            || (self.open.is_err() || !open.is_empty()) && {
                let next = (self.its.rhythm).next(last, open, &self.seen, self.troubles);
                now >= next
            }
        {
            return true;
        }
        // Nobody else finishes what a stopped program has left. While one is at work it holds the lock.
        now >= last + self.its.rhythm.after(self.troubles)
            && open.iter().any(|one| one.is_left(&self.its.home))
    }

    fn is_idle(&self) -> bool {
        matches!(&self.open, Ok(open) if open.is_empty())
            && self.jobs.is_empty()
            && self.work.jobs.is_none()
            && self.work.servers.is_none()
            && self.last.is_some()
            && self.its.page.address().is_none()
    }

    fn ends(&mut self, end: End) -> Result<(), Refusal> {
        if !self.its.home.node().exists() {
            // Writing would make a part of the home again.
            return Ok(());
        }
        let now = self.clock.now();
        self.log.say(now, end.says());
        self.state.page = None;
        for work in &mut self.state.work {
            work.next = None;
        }
        self.state.ended = Some(Ended {
            at: now,
            says: end.says().to_owned(),
        });
        self.state.write(&self.its.home)
    }
}
