//! The work that goes on beside the watch: what it is in the middle of, and when it looks at the jobs, the fleets, the
//! pools and the models.

use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

use anyrig_fleets::keeper;
use anyrig_provider_contract::names::without_names;
use anyrig_types::cause::Refusal;
use jiff::Timestamp;
use tokio::{sync::oneshot, time::timeout};

use crate::{
    Page, Watch, What,
    fleets::{self, Keeper},
    jobs::{self, Tended},
    look::{self, Looked, Priced},
};

/// What it is in the middle of.
#[derive(Default)]
pub(crate) struct Doing {
    pub(crate) servers: Option<oneshot::Receiver<Result<Looked, Refusal>>>,
    pub(crate) prices: Option<oneshot::Receiver<Result<Priced, Refusal>>>,
    /// The background jobs. It can take minutes, because the next server of a job may start in it, and meanwhile the
    /// servers are looked at as always.
    pub(crate) jobs: Option<oneshot::Receiver<Result<Tended, Refusal>>>,
    /// The fleets, the pools and the models. It can take minutes too, for the same reason.
    pub(crate) fleets: Option<oneshot::Receiver<Result<keeper::Looked, Refusal>>>,
    /// How busy the servers are. It rides on each look and has no time of its own.
    pub(crate) usage: Option<oneshot::Receiver<Result<(), Refusal>>>,
    pub(crate) looked: Option<Result<Looked, Refusal>>,
    pub(crate) priced: Option<Result<Priced, Refusal>>,
    pub(crate) tended: Option<Result<Tended, Refusal>>,
    pub(crate) kept: Option<Result<keeper::Looked, Refusal>>,
}

impl Doing {
    /// Done once one of them has something to say.
    pub(crate) async fn comes(&mut self) {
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
            kept = of(&mut self.fleets) => {
                (self.fleets, self.kept) = (None, Some(kept.unwrap_or_else(broke)));
            }
            // What went wrong there is told by `anyrig usage`, and nothing that this service watches depends on it.
            _ = of(&mut self.usage) => self.usage = None,
        }
    }

    /// Waits for a look at the servers that is under way.
    pub(crate) async fn last(&mut self, most: Duration) {
        (self.prices, self.usage, self.jobs, self.fleets) = (None, None, None, None);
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

impl<P: Page> Watch<P> {
    /// When it looks at the jobs again. Nothing while none is open.
    pub(crate) fn jobs_at(&self) -> Option<Timestamp> {
        let Some((last, _)) = self.tended else {
            return (!self.jobs.is_empty()).then(|| self.clock.now());
        };
        self.its.rhythm.next_for_jobs(last, &self.jobs)
    }

    /// Takes in what came of looking at the jobs.
    pub(crate) fn hears_of_jobs(&mut self) {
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
    pub(crate) fn sees_the_jobs(&mut self) {
        let is_free = self.work.jobs.is_none() && self.work.servers.is_none();
        let is_due = self.jobs_at();
        if is_free && is_due.is_some_and(|at| at <= self.now_after(self.tended)) {
            let (providers, home) = (self.its.providers, self.its.home.clone());
            let told = self.is_told.clone();
            let work = move || jobs::tend(providers, &home, &told);
            self.work.jobs = Some(look::beside(work));
        }
    }

    /// When it looks at the fleets, the pools and the models again. Nothing while none is open.
    pub(crate) fn fleets_at(&self) -> Option<Timestamp> {
        let next = |(last, _)| last + self.its.rhythm.fleets;
        let next = self.kept.map_or_else(|| self.clock.now(), next);
        self.has_fleets.then_some(next)
    }

    /// Takes in what came of looking at them.
    pub(crate) fn hears_of_fleets(&mut self) {
        let Some(kept) = self.work.kept.take() else {
            return;
        };
        let now = self.clock.now();
        self.kept = Some((now, Instant::now()));
        let (says, is_well) = match &kept {
            Ok(looked) => (fleets::says(looked), looked.wrong.is_empty()),
            Err(why) => (without_names(why).message, false),
        };
        match kept {
            Ok(looked) => {
                let wrong = looked.wrong.into_iter().map(|why| why.message);
                let lines: BTreeSet<_> = looked.says.into_iter().chain(wrong).collect();
                // The same state at every look is one line.
                for line in lines.difference(&self.told_of_fleets) {
                    self.log.say(now, line);
                }
                self.told_of_fleets = lines;
            }
            Err(_) => self.log.say(now, &says),
        }
        let its = self.state.of(What::Fleets);
        (its.last, its.says, its.is_well) = (Some(now), says, is_well);
        // It may have ended the last of them, or started a server.
        self.reads();
        self.write();
    }

    /// Looks at them when that is due. It may start a server, so it waits for a look at the servers that is under way:
    /// that one says first which of them are gone.
    pub(crate) fn sees_the_fleets(&mut self) {
        let is_free = self.work.fleets.is_none() && self.work.servers.is_none();
        let is_due = self.fleets_at();
        if is_free && is_due.is_some_and(|at| at <= self.now_after(self.kept)) {
            let its = &self.its;
            let begin = || Keeper::begin(its.providers, &its.home, &self.is_told);
            self.work.fleets = Some(self.keeper.get_or_insert_with(begin).looks());
        }
    }
}
