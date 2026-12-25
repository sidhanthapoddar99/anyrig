//! What a screen asked for, each piece on a thread of its own, so the screen stays usable and the work goes on
//! when nobody looks any more.
//!
//! Every piece has a key that the screen made up once, for one form. Asking again with it gives the same piece
//! back, so a second click, a second page or a repeated request never does it twice.

mod catalog;
mod choosing;
mod handle;
mod job;
mod kept;
mod look;
mod money;
mod quote;
mod work;

use std::{
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
};

use anyrig_base::{home::Home, random};
use anyrig_config::{Config, Place, Project};
use anyrig_lifecycle::{Size, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    words::count,
};
use jiff::Timestamp;

pub use catalog::{JobSearch, PriceSearch, RegionSearch};
pub use job::{Fact, Failure, Job, Kind, Left, State, Step, StepState};
pub use kept::{KeptAct, KeptQuote, Seen as KeptSeen};
pub use look::Search;
pub use money::{Asking, BillSearch, CreditSearch, ReportSearch, Saved};
pub use quote::{EndQuote, EndRow, ExtendQuote, StartQuote};

use self::handle::{Failed, Finished, Handle};
use crate::{
    Engine, Providers,
    choose::Chosen,
    end, extend,
    form::{Form, Wrong},
    project::is_as_seen,
    start,
};

/// How many pieces of finished work are remembered, for a page that comes back later.
const REMEMBERED: usize = 20;
const LONGEST_KEY: usize = 200;

#[derive(Clone)]
pub struct Jobs(Arc<Shared>);

/// A key that nobody had before, for a screen that has no other way to make one up.
pub fn fresh_key() -> Result<String, Refusal> {
    let bytes = random::bytes::<16>()?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

struct Shared {
    providers: Providers,
    home: Home,
    /// Where to look for a project file.
    place: Option<Place>,
    /// Called after every change, from whichever thread made it.
    changed: Box<dyn Fn() + Send + Sync>,
    all: Mutex<All>,
    /// The forms that were filled in lately, with the choice behind each.
    chose: Mutex<VecDeque<(Form, Chosen)>>,
}

#[derive(Default)]
struct All {
    /// Oldest first.
    entries: Vec<Entry>,
    /// The program is about to end, so nothing new begins.
    is_closed: bool,
}

struct Entry {
    job: Job,
    asked: Asked,
    stop: Arc<Stop>,
}

/// What was asked for, to tell a repeat from another request that has the same key by mistake.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Start {
        form: Box<Form>,
        most: Usd,
        project: Option<Project>,
    },
    Extend {
        id: RecordId,
        end: Timestamp,
        most: Usd,
    },
    End {
        ids: Vec<RecordId>,
    },
    Kept {
        act: Box<KeptAct>,
        seen: KeptSeen,
    },
}

impl Entry {
    /// The job as it stands now. A start learns the IDs of its servers while it runs.
    fn seen(&self) -> Job {
        let mut job = self.job.clone();
        if job.servers.is_empty() {
            job.servers.extend_from_slice(self.stop.servers());
        }
        job
    }

    fn cut_off(&self) -> Refusal {
        match &self.asked {
            Asked::Start { .. } => start::cut_off(self.stop.servers()),
            Asked::Extend { id, .. } => extend::cut_off(id),
            Asked::End { ids } => end::cut_off(ids),
            Asked::Kept { .. } => kept::cut_off(),
        }
    }
}

impl Jobs {
    pub fn new(
        providers: Providers,
        home: Home,
        place: Option<Place>,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            providers,
            home,
            place,
            changed: Box::new(changed),
            all: Mutex::default(),
            chose: Mutex::default(),
        }))
    }

    /// The providers that it works with, for a screen that asks them something of its own.
    pub fn providers(&self) -> Providers {
        self.0.providers
    }

    /// The records and the person's config as they stand now, for what a screen shows beside the servers.
    pub fn to_look(&self) -> Result<Engine, Refusal> {
        Engine::to_look(self.0.providers, self.0.home.clone())
    }

    /// The same with the project file that is in force, for what may start something.
    pub fn to_start(&self) -> Result<Engine, Refusal> {
        Engine::open(self.0.providers, self.0.home.clone(), self.0.config()?)
    }

    /// Every piece that is at work or was finished lately, newest first.
    pub fn list(&self) -> Vec<Job> {
        self.0
            .lock()
            .entries
            .iter()
            .rev()
            .map(Entry::seen)
            .collect()
    }

    /// Starts a server for this form. `most` is what the person saw that it can cost at most, and a start that
    /// could cost more by now is refused. `project` is the project file that they saw with it, and a start under
    /// another one is refused too.
    pub fn start(
        &self,
        key: &str,
        form: &Form,
        most: Usd,
        project: Option<Project>,
    ) -> Result<Job, Wrong> {
        let asked = Asked::Start {
            form: Box::new(form.clone()),
            most,
            project: project.clone(),
        };
        if let Some(job) = self.again(key, &asked)? {
            return Ok(job);
        }
        let config = self.0.config()?;
        choosing::is_closed(form, &config)?;
        is_as_seen(config.project.as_ref(), project.as_ref())?;
        let wanted = form.wanted(&config)?;
        let (account, mut request) = wanted.request(&config)?;
        request.key = Some(key.to_owned());
        let title = match wanted.size {
            Some(size) => format!("Starting {}, {}", request.name, count_of(size)),
            None => format!("Starting {}", request.name),
        };
        let steps = work::START_STEPS.map(Step::to_do).into();
        let asked_for = work::Asked {
            account,
            request,
            how: wanted.how,
            size: wanted.size,
            seen: most,
            chosen: self.0.chose(form),
        };
        let work = move |handle: &Handle| work::start(handle, config, asked_for);
        Ok(self.begin(key, asked, Kind::Start, title, steps, work)?)
    }

    /// Moves the end of a server to `end`, and no further when it is asked for again. `most` is what the person
    /// saw that the server can cost at most until then.
    pub fn extend(
        &self,
        key: &str,
        id: &RecordId,
        end: Timestamp,
        most: Usd,
    ) -> Result<Job, Refusal> {
        let asked = Asked::Extend {
            id: id.clone(),
            end,
            most,
        };
        if let Some(job) = self.again(key, &asked)? {
            return Ok(job);
        }
        let name = self.0.called(id)?;
        let title = format!("Extending {name}");
        let steps = work::EXTEND_STEPS.map(Step::to_do).into();
        let its = id.clone();
        let work = move |handle: &Handle| work::extend(handle, &name, &its, end, most);
        self.begin(key, asked, Kind::Extend, title, steps, work)
    }

    /// Ends the servers that were picked one by one, once what was typed says that exactly these are meant.
    pub fn end(&self, key: &str, ids: &[RecordId], typed: &str) -> Result<Job, Refusal> {
        let asked = Asked::End { ids: ids.to_vec() };
        if let Some(job) = self.again(key, &asked)? {
            return Ok(job);
        }
        let (engine, _) = end::open(self.0.providers, self.0.home.clone(), ids)?;
        let picked = end::Picked::of(&engine, ids)?;
        picked.check(typed)?;
        let servers = picked.servers;
        let title = format!("Ending {}", work::together(&servers));
        let steps = servers.iter().map(|server| {
            let name = server.called();
            Step::to_do(format!(
                "End {name}, and wait until the provider says that it is gone"
            ))
        });
        let steps = steps.collect();
        let work = move |handle: &Handle| work::end(handle, servers);
        self.begin(key, asked, Kind::End, title, steps, work)
    }

    /// Tells a start to stop. It ends what it has started, and the job says so.
    pub fn stop(&self, key: &str) -> Result<Job, Refusal> {
        let job = {
            let mut all = self.0.lock();
            let entry = all.entries.iter_mut().find(|one| one.job.key == key);
            let entry = entry.ok_or_else(no_such_job)?;
            if entry.job.kind != Kind::Start {
                return Err(Refusal::new(
                    Cause::Usage,
                    "Only a start can be stopped",
                    "Wait until this is done",
                ));
            }
            entry.stop_it();
            entry.seen()
        };
        (self.0.changed)();
        Ok(job)
    }

    /// Takes a finished piece off the screens.
    pub fn forget(&self, key: &str) -> Result<(), Refusal> {
        {
            let mut all = self.0.lock();
            let at = all.entries.iter().position(|one| one.job.key == key);
            let at = at.ok_or_else(no_such_job)?;
            if all.entries[at].job.state.is_at_work() {
                return Err(Refusal::new(
                    Cause::Busy,
                    "This is still at work",
                    "Wait until it is done",
                ));
            }
            all.entries.remove(at);
        }
        (self.0.changed)();
        Ok(())
    }

    pub fn is_at_work(&self) -> bool {
        let all = self.0.lock();
        all.entries.iter().any(|one| one.job.state.is_at_work())
    }

    /// Lets nothing new begin and tells every start to stop. Gives what is still at work. The program should
    /// go on until [`Self::is_at_work`] is false.
    pub fn close(&self) -> Vec<Job> {
        let left = {
            let mut all = self.0.lock();
            all.is_closed = true;
            let at_work = all.entries.iter_mut();
            let at_work = at_work.filter(|one| one.job.state.is_at_work());
            at_work
                .map(|entry| {
                    if entry.job.kind == Kind::Start {
                        entry.stop_it();
                    }
                    entry.seen()
                })
                .collect()
        };
        (self.0.changed)();
        left
    }

    /// Lets nothing new begin, unless something is at work. For a program that another one is about to replace.
    pub fn close_when_idle(&self) -> bool {
        let mut all = self.0.lock();
        let is_idle = all.entries.iter().all(|one| !one.job.state.is_at_work());
        all.is_closed |= is_idle;
        is_idle
    }

    /// What is true when the program ends now, in the middle of everything that is at work.
    pub fn cut_off(&self) -> Option<Refusal> {
        let all = self.0.lock();
        let at_work = all.entries.iter();
        let at_work = at_work.filter(|one| one.job.state.is_at_work());
        let mut each = at_work.map(Entry::cut_off);
        let first = each.next()?;
        Some(each.fold(first, |all, one| {
            Refusal::new(
                all.cause,
                format!("{}. {}", all.message, one.message),
                format!("{}. {}", all.fix, one.fix),
            )
        }))
    }

    /// The job that has this key already, when it was asked for the same.
    fn again(&self, key: &str, asked: &Asked) -> Result<Option<Job>, Refusal> {
        self.0.lock().again(key, asked)
    }

    fn begin(
        &self,
        key: &str,
        asked: Asked,
        kind: Kind,
        title: String,
        steps: Vec<Step>,
        work: impl FnOnce(&Handle) -> Result<Finished, Failed> + Send + 'static,
    ) -> Result<Job, Refusal> {
        if key.trim().is_empty() || key.len() > LONGEST_KEY || key.chars().any(char::is_control) {
            return Err(Refusal::new(
                Cause::Usage,
                "The key of this request cannot be used",
                format!("Give one of 1 to {LONGEST_KEY} letters that is new for each request"),
            ));
        }
        let servers = match &asked {
            Asked::Start { .. } | Asked::Kept { .. } => Vec::new(),
            Asked::Extend { id, .. } => vec![id.clone()],
            Asked::End { ids } => ids.clone(),
        };
        let stop = Arc::new(Stop::default());
        let entry = Entry {
            job: Job {
                key: key.to_owned(),
                kind,
                state: State::Running,
                title,
                servers,
                began_at: self.0.now(),
                finished_at: None,
                steps,
                notes: Vec::new(),
                says: None,
                facts: Vec::new(),
                failure: None,
            },
            asked,
            stop: stop.clone(),
        };
        let job = {
            let mut all = self.0.lock();
            // Somebody else may have asked in the meantime, so this looks under the same lock that takes it.
            if let Some(job) = all.again(key, &entry.asked)? {
                return Ok(job);
            }
            if all.is_closed {
                return Err(Refusal::new(
                    Cause::Busy,
                    "anyrig is about to stop, so nothing new begins",
                    "Ask again once it runs again",
                ));
            }
            let job = entry.job.clone();
            all.entries.push(entry);
            job
        };
        (self.0.changed)();
        let handle = Handle {
            shared: self.0.clone(),
            key: key.to_owned(),
            stop,
        };
        // Its own thread and not one of a pool: a provider or a server may take minutes to answer.
        thread::spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| work(&handle)));
            handle.finish(result.unwrap_or_else(|_| Err(handle.broke_off())));
        });
        Ok(job)
    }
}

impl All {
    fn again(&self, key: &str, asked: &Asked) -> Result<Option<Job>, Refusal> {
        let Some(entry) = self.entries.iter().find(|one| one.job.key == key) else {
            return Ok(None);
        };
        if entry.asked == *asked {
            return Ok(Some(entry.seen()));
        }
        Err(Refusal::new(
            Cause::KeyTaken,
            "This was asked for before, and differently",
            "Look at what came of it, and begin again when you need another one",
        ))
    }
}

impl Entry {
    fn stop_it(&mut self) {
        if self.job.state == State::Running {
            self.stop.ask();
            self.job.state = State::Stopping;
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, All> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> Timestamp {
        (self.providers.clock)(self.home.root()).now()
    }

    fn config(&self) -> Result<Config, Refusal> {
        let names = self.providers.names;
        Config::read(&self.home.config(), names)?.in_project(self.place.as_ref(), names)
    }
}

/// Such as "3 servers".
fn count_of(size: Size) -> String {
    count(size.count as usize, "server")
}

fn no_such_job() -> Refusal {
    Refusal::new(
        Cause::NotFound,
        "anyrig no longer knows of this",
        "Look at the list of servers",
    )
}

#[cfg(test)]
mod tests;
