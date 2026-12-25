//! The next server of a job that lost its own. It starts under the most and the longest time that a person set
//! for all of them, and under every cap and quota, like any other server.
//!
//! - One server at a time: the one before is gone by its provider's word, and a request that may have started one is
//!   asked again with the same key, which gives that one back.
//! - An end that is due goes first. Before each start the records are compared with what the providers say.
//! - Where a person left the place to anyrig, each next one is chosen anew, by the prices, the caps and the quotas of
//!   that moment, and only among the logins that they agreed to. It is written down before anybody is asked for it.
//! - After three starts in a row on which the job never ran it stops, because each of them can cost an hour.

use anyrig_actions::{
    Engine, Login,
    choose::{Kind, Pays},
    frame::{self, MOST_FAILED, Next as Room, Whose, is_a_no},
    start::Wanted,
};
use anyrig_base::steps;
use anyrig_lifecycle::Stop;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    record::Record,
    words::count,
};

use self::left::{InRoom, Left};
use crate::{
    job::{Job, JobState},
    plan::{Again, NextServer},
    ways::Jobs,
};

mod left;

impl Jobs<'_> {
    /// Starts the next server and begins the job there, from its newest whole save. It is called again and again
    /// until that worked, and asking twice starts one server.
    pub(crate) async fn go_on(&self, job: &mut Job) -> Result<(), Refusal> {
        if job.is_to_stop {
            return self.stop_between(job).await;
        }
        let Some(again) = job.again.clone() else {
            job.state = JobState::Lost;
            return self.close(job).await;
        };
        if again.tries.waits(self.now()) {
            return Ok(());
        }
        let account = &again.account;
        let looked = self.engine.look_first(Login {
            provider: &account.provider,
            profile: &account.profile,
        });
        let is_known = looked.await;
        if again.frame.is_none() {
            // It is the only place. Where others will do, one of them may answer.
            is_known.clone()?;
        }
        let started = match self.what_is_next(job, &again).await {
            Ok(Next::Server(next)) => {
                steps::reached("job.next-recorded");
                self.start_next(job, &again, &next, is_known.is_ok()).await
            }
            Ok(Next::No(state, why)) => {
                job.state = state;
                job.why = Some(why);
                return self.close(job).await;
            }
            Err(why) => Err(why),
        };
        match started {
            Ok(record) => {
                job.server = Some(record.id.clone());
                job.state = JobState::Starting;
                job.why = None;
                self.change(job, |again| {
                    (again.next, again.tries.next_try) = (None, None)
                })?;
                steps::reached("job.next-started");
                self.set_up(job, &record).await
            }
            // While one is open for it, the job goes on there.
            Err(why) if why.cause == Cause::CapReached && !self.count_next(job)? => {
                job.state = JobState::OutOfMoney;
                job.why = Some(why.message);
                self.change(job, |again| again.next = None)?;
                self.close(job).await
            }
            Err(why) => self.gave_none(job, why).await,
        }
    }

    /// Asks for the next server the way that a program asks for one: with the config, the project, the caps and the
    /// quotas as they stand now.
    async fn start_next(
        &self,
        job: &Job,
        again: &Again,
        next: &NextServer,
        is_known: bool,
    ) -> Result<Record, Refusal> {
        let (engine, what) = (self.now_for(job, again)?, &next.what);
        let wanted = Wanted {
            time: Some(next.time),
            traffic_out_gib: again.traffic_out_gib,
            max_usd: Some(next.max_usd),
            key: Some(key_of_next(job)),
            name: Some(again.name.clone()),
            description: Some(again.description.clone()),
            project: again.project.clone(),
            labels: again.labels.clone().into_iter().collect(),
            from: again.from.clone(),
            ..Wanted::default()
        };
        let its = Its::of(job);
        let mut request = frame::request(&engine, its.whose(), what, wanted)?;
        request.sends = self.next_sends(job, next.time)?;
        request.most_per_hour = again.frame.as_ref().and_then(|frame| frame.most_per_hour);
        let first = &again.account;
        if !is_known || !what.pays.is(&first.provider, &first.profile) {
            // What runs at this login has to be known before money is spent there.
            frame::look_there(&engine, &what.pays).await?;
        }
        self.can_go_back(job, (&what.pays.provider, &what.region))
            .await?;
        let reason = next.reason.as_deref();
        let stop = Stop::default();
        let started = frame::start(&engine, what, &request, None, reason, &stop);
        let first = started.await?.started.servers.into_iter().next();
        first.ok_or_else(|| Refusal::internal("A start gave no server"))
    }

    /// What follows from a start that gave no server. One that may be running is asked for again with the same key.
    /// Once it is sure that none runs, the next try may ask for something else.
    async fn gave_none(&self, job: &mut Job, why: Refusal) -> Result<(), Refusal> {
        let had = job.before.len();
        let is_open = self.count_next(job)?;
        let was_paid = job.before.len() > had;
        if is_open || !(was_paid || is_a_no(why.cause)) {
            let now = self.now();
            self.change(job, |again| again.tries.again_soon(now))?;
            return Err(why);
        }
        let now = self.now();
        self.change(job, |again| {
            let there = again.next.take().map(|next| next.what);
            again.tries.failed(there, now);
        })?;
        if self.gives_up(job, &why.message).await? {
            return Ok(());
        }
        Err(why)
    }

    /// Closes the job once too many starts in a row gave no server on which it ran. What it saved stays.
    pub(crate) async fn gives_up(&self, job: &mut Job, why: &str) -> Result<bool, Refusal> {
        let failed = job.again.as_ref().map_or(0, |again| again.tries.failed);
        if failed < MOST_FAILED {
            return Ok(false);
        }
        job.state = JobState::NoServer;
        job.why = Some(format!(
            "{} in a row gave none on which it ran, so no other one is tried. The last time: {}",
            count(failed as usize, "start"),
            why.trim_end_matches('.')
        ));
        self.close(job).await?;
        Ok(true)
    }

    /// The next server, written down before it is asked for.
    async fn what_is_next(&self, job: &mut Job, again: &Again) -> Result<Next, Refusal> {
        if let Some(next) = &again.next {
            // While a server is open for it, asking for something else could start a second one.
            if self.settle_next(job).await? {
                return Ok(Next::Server(next.clone()));
            }
            self.change(job, |again| again.next = None)?;
        }
        // Money and time are counted anew for each try, because the one before may have cost both.
        let room = match self.what_is_left(job, again)? {
            Left::Room(room) => room,
            Left::No(state, why) => return Ok(Next::No(state, why)),
        };
        let next = self.place_for(job, again, room).await?;
        self.change(job, |again| again.next = Some(next.clone()))?;
        Ok(Next::Server(next))
    }

    /// Where the next server runs: at the one place that somebody named, or the best one inside of what they left open.
    async fn place_for(
        &self,
        job: &Job,
        again: &Again,
        room: InRoom,
    ) -> Result<NextServer, Refusal> {
        let InRoom {
            time,
            max_usd,
            paid,
        } = room;
        let Some(frame) = &again.frame else {
            let account = &again.account;
            return Ok(NextServer {
                time,
                max_usd,
                what: Kind {
                    pays: Pays {
                        provider: account.provider.clone(),
                        profile: account.profile.clone(),
                    },
                    region: again.region.clone(),
                    server_type: again.server_type.clone(),
                    paid,
                },
                reason: None,
            });
        };
        let sends = self.next_sends(job, time)?;
        let sends = sends.map(|its| its.to).unwrap_or_default();
        let next = Room {
            time,
            max_usd: Some(max_usd),
            paid,
            size: None,
            traffic_out_gib: again.traffic_out_gib,
            sends: &sends,
            from: again.from.as_ref(),
            but: &again.tries.not_there,
        };
        let (engine, its) = (self.now_for(job, again)?, Its::of(job));
        let (what, reason) = frame.place(&engine, its.whose(), next).await?;
        Ok(NextServer {
            time,
            max_usd,
            what,
            reason: Some(reason),
        })
    }

    /// Settles what the last request for a next server came to, and says whether a server is open for it. One
    /// whose start stopped halfway is ended here.
    async fn settle_next(&self, job: &mut Job) -> Result<bool, Refusal> {
        for record in self.asked_for(job)?.iter().filter(|one| one.is_open()) {
            let provider = self.provider_of(record)?;
            let life = self.engine.life(&*provider);
            life.recover_one(&record.id, self.engine.answer()).await?;
        }
        self.count_next(job)
    }

    /// The same by the records alone. A server that is gone before the job began on it joins the ones that the
    /// job lost, because it was paid for.
    pub(crate) fn count_next(&self, job: &mut Job) -> Result<bool, Refusal> {
        let all = self.asked_for(job)?;
        if all.iter().any(Record::is_open) {
            return Ok(true);
        }
        for record in all {
            let spent = self.most_spent(std::slice::from_ref(&record.id));
            // The job never began there.
            self.count_none(job, &record.id)?;
            // The provider said that this one never started.
            if spent != Ok(Usd::ZERO) {
                job.before.push(record.id);
            }
        }
        Ok(false)
    }

    /// The records of all servers that were asked for as the next one of the job. A record is written before the
    /// provider is asked, so without an open one nothing runs.
    pub(crate) fn asked_for(&self, job: &Job) -> Result<Vec<Record>, Refusal> {
        let key = key_of_next(job);
        let mut all = self.engine.store.list(false)?.sound;
        all.retain(|record| {
            let request = record.server().and_then(|server| server.request.as_ref());
            record.requester == self.engine.node && request.is_some_and(|its| its.key == key)
        });
        Ok(all)
    }

    fn change(&self, job: &mut Job, change: impl FnOnce(&mut Again)) -> Result<(), Refusal> {
        if let Some(again) = &mut job.again {
            change(again);
        }
        self.keep(job)
    }

    /// The engine under the config as it stands now, with the job's project file.
    fn now_for(&self, job: &Job, again: &Again) -> Result<Engine, Refusal> {
        let its = Its::of(job);
        frame::under_now(self.engine, its.whose(), again.project_file.as_deref())
    }
}

/// How a refusal names a job.
struct Its {
    what: String,
    stop: String,
}

impl Its {
    fn of(job: &Job) -> Self {
        Self {
            what: format!("job {}", job.id),
            stop: format!("anyrig jobs stop {}", job.id),
        }
    }

    fn whose(&self) -> Whose<'_> {
        Whose {
            what: &self.what,
            stop: &self.stop,
        }
    }
}

/// What comes after a server that is gone.
enum Next {
    Server(NextServer),
    No(JobState, String),
}

/// The key of the request for the next server, new for each one that the job had.
fn key_of_next(job: &Job) -> String {
    format!("{}-{}", job.id, job.before.len())
}
