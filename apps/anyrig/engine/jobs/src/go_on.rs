//! The next server of a job that lost its own. It starts under the most and the longest time that a person set
//! for all of them, and under every cap and quota, like any other server.
//!
//! - One server at a time: the one before is gone by its provider's word, and a request that may have started one is
//!   asked again with the same key, which gives that one back.
//! - An end that is due goes first. Before each start the records are compared with what the providers say.
//! - After three starts in a row on which the job never ran it stops, because each of them can cost an hour.

use std::path::Path;

use anyrig_actions::{
    Engine, Login,
    start::{How, Wanted, unseen},
};
use anyrig_base::steps;
use anyrig_caps::{Book, Cost, Money, sum};
use anyrig_config::{Config, Place};
use anyrig_lifecycle::{Request, SHORTEST, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    server::EndedHow,
    words::count,
};
use jiff::SignedDuration;

use crate::{
    job::{Job, JobState},
    plan::{Again, NextServer},
    ways::Jobs,
};

/// How long it waits after a start that gave no server. After the second in a row it is twice as long.
const PAUSE: SignedDuration = SignedDuration::from_mins(10);
/// How long it waits when nobody could say whether a server can start.
const SOON: SignedDuration = SignedDuration::from_mins(1);
/// So many starts in a row may fail.
const MOST_FAILED: u32 = 3;
/// After this many servers in a row that were taken back, `any` stops trying Spot.
const TAKEN: usize = 2;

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
        if again.next_try.is_some_and(|at| at > self.now()) {
            return Ok(());
        }
        let account = &again.account;
        self.engine
            .look_first(Login {
                provider: &account.provider,
                profile: &account.profile,
            })
            .await?;
        let next = match self.what_is_next(job, &again).await? {
            Next::Server(next) => next,
            Next::No(state, why) => {
                job.state = state;
                job.why = Some(why);
                return self.close(job).await;
            }
        };
        steps::reached("job.next-recorded");
        match self.start_next(job, &again, &next).await {
            Ok(record) => {
                job.server = Some(record.id.clone());
                job.state = JobState::Starting;
                job.why = None;
                self.change(job, |again| (again.next, again.next_try) = (None, None))?;
                steps::reached("job.next-started");
                self.set_up(job, &record).await
            }
            Err(why) if why.cause == Cause::CapReached => {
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
    ) -> Result<Record, Refusal> {
        let engine = self.engine.under(self.config_of(again)?)?;
        let request = request(&engine, job, again, next)?;
        let account = &again.account;
        let provider = engine.provider(&account.provider, &account.profile)?;
        let life = engine.life(&*provider);
        let started = unseen(&life, &request, None, next.paid, &Stop::default()).await?;
        let first = started.started.servers.into_iter().next();
        first.ok_or_else(|| Refusal::internal("A start gave no server"))
    }

    /// What follows from a start that gave no server. One that may be running is asked for again with the same key.
    /// Once it is sure that none runs, the next try may ask for something else.
    async fn gave_none(&self, job: &mut Job, why: Refusal) -> Result<(), Refusal> {
        let had = job.before.len();
        let is_open = self.count_next(job)?;
        let was_paid = job.before.len() > had;
        if is_open || !(was_paid || is_a_no(why.cause)) {
            let at = self.now() + SOON;
            self.change(job, |again| again.next_try = Some(at))?;
            return Err(why);
        }
        let failed = job.again.as_ref().map_or(0, |again| again.failed) + 1;
        let at = self.now() + PAUSE * i32::try_from(failed).unwrap_or(1);
        self.change(job, |again| {
            again.failed = failed;
            (again.next, again.next_try) = (None, Some(at));
        })?;
        if self.gives_up(job, &why.message).await? {
            return Ok(());
        }
        Err(why)
    }

    /// Closes the job once too many starts in a row gave no server on which it ran. What it saved stays.
    pub(crate) async fn gives_up(&self, job: &mut Job, why: &str) -> Result<bool, Refusal> {
        let failed = job.again.as_ref().map_or(0, |again| again.failed);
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
        // A server is open for it, and asking for something else could start a second one.
        if let Some(next) = &again.next
            && self.settle_next(job).await?
        {
            return Ok(Next::Server(next.clone()));
        }
        // Money and time are counted anew for each try, because the one before may have cost both.
        let next = self.next_server(job, again)?;
        if let Next::Server(next) = &next {
            self.change(job, |again| again.next = Some(next.clone()))?;
        }
        Ok(next)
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

    /// The config as it stands now, with the job's project file. Whoever lowered a cap or took a right away
    /// meanwhile is heard.
    fn config_of(&self, again: &Again) -> Result<Config, Refusal> {
        let names = self.engine.names();
        let config = Config::read(&self.engine.home.config(), names)?;
        // The folder of that file and nothing above it, because this program stands in another one now.
        let folder = again.project_file.as_deref().map(Path::new);
        let folder = folder.and_then(Path::parent).map(Path::to_owned);
        let place = folder.map(|folder| Place::at(folder.clone(), Some(folder)));
        let config = config.in_project(place.as_ref(), names)?;
        if again.project_file.is_some() && config.project.is_none() {
            return Err(Refusal::new(
                Cause::Project,
                "The project file that this job was started under is gone, so no other server starts for it",
                format!(
                    "Put it back at {}",
                    again.project_file.as_deref().unwrap_or_default()
                ),
            ));
        }
        Ok(config)
    }

    fn next_server(&self, job: &Job, again: &Again) -> Result<Next, Refusal> {
        let left = again.until.duration_since(self.now());
        if left < SHORTEST {
            return Ok(Next::No(
                JobState::OutOfTime,
                "its longest time is nearly over, and a server runs for at least an hour"
                    .to_owned(),
            ));
        }
        let spent = self.most_spent(&job.before)?;
        let Some(max_usd) = less(again.max_usd, spent) else {
            return Ok(Next::No(
                JobState::OutOfMoney,
                format!(
                    "its servers can have cost {spent}, and the most for all of them is {}",
                    again.max_usd
                ),
            ));
        };
        let paid = match again.paid {
            How::Any if self.was_taken_back_often(&job.before)? => How::OnDemand,
            paid => paid,
        };
        Ok(Next::Server(NextServer {
            // Whole minutes, so that the same request reads the same after it was written down.
            time: SignedDuration::from_mins(again.time.min(left).as_mins()),
            max_usd,
            paid,
        }))
    }

    /// What the job's servers have cost, by anyrig's own count and at the price of their start.
    pub(crate) fn cost_of(&self, servers: &[RecordId]) -> Result<Usd, Refusal> {
        self.sum_of(servers, |money| money.cost)
    }

    /// The most that they can have cost, which is what counts against the most of the job.
    fn most_spent(&self, servers: &[RecordId]) -> Result<Usd, Refusal> {
        self.sum_of(servers, |money| money.counted)
    }

    /// A cost that nobody knows is a refusal, because taking it for nothing would let the job pass its most.
    fn sum_of(
        &self,
        servers: &[RecordId],
        which: fn(&Money<'_>) -> Option<Cost>,
    ) -> Result<Usd, Refusal> {
        let records = self.engine.store.list(false)?;
        let book = Book::open(
            &records,
            &[],
            &self.engine.config,
            self.now(),
            self.engine.zone(),
        )?;
        let mut costs = Vec::new();
        for id in servers {
            let cost = book.server(id).and_then(which).ok_or_else(|| {
                Refusal::new(
                    Cause::CannotTell,
                    format!(
                        "Nobody knows what server {id} cost, so no other one starts for the job"
                    ),
                    "Stop the job with anyrig jobs stop, and start it again",
                )
            })?;
            costs.push(cost.amount);
        }
        sum(costs.into_iter())
    }

    /// Whether the last servers of the job were all taken back.
    fn was_taken_back_often(&self, servers: &[RecordId]) -> Result<bool, Refusal> {
        let mut taken = 0;
        for id in servers.iter().rev().take(TAKEN) {
            let record = self.server(id)?;
            let how = record.server().and_then(|server| server.taking.ended_how);
            taken += usize::from(how == Some(EndedHow::TakenBack));
        }
        Ok(taken >= TAKEN)
    }
}

/// What comes after a server that is gone.
enum Next {
    Server(NextServer),
    No(JobState, String),
}

/// The request, by the way that every request goes, so that whoever took a right away from this account or this project
/// meanwhile is heard.
fn request(
    engine: &Engine,
    job: &Job,
    again: &Again,
    next: &NextServer,
) -> Result<Request, Refusal> {
    let login = &again.account;
    let account = engine.config.account_of(&login.provider, &login.profile);
    let (account, _) = account.ok_or_else(|| {
        Refusal::new(
            Cause::Config,
            format!(
                "config.toml has no account any more with the login that job {} was started with, so no other server \
                 starts for it",
                job.id
            ),
            format!("Put the account back, or stop the job: anyrig jobs stop {}", job.id),
        )
    })?;
    let wanted = Wanted {
        account: Some(account.to_owned()),
        server_type: Some(again.server_type.clone()),
        region: Some(again.region.clone()),
        capacity: next.paid.capacity(),
        time: Some(next.time),
        max_usd: Some(next.max_usd),
        key: Some(key_of_next(job)),
        name: Some(again.name.clone()),
        description: Some(again.description.clone()),
        project: again.project.clone(),
        labels: again.labels.clone().into_iter().collect(),
        size: None,
        from: again.from.clone(),
    };
    let request = wanted.request(&engine.config);
    Ok(request.map_err(|wrong| wrong.refusal)?.1)
}

/// Whether the provider said that it starts none, or none that can be used. After every other refusal nobody knows, or
/// the reason is on this computer.
const fn is_a_no(cause: Cause) -> bool {
    matches!(
        cause,
        Cause::NoCapacity
            | Cause::QuotaFull
            | Cause::WrongRegion
            | Cause::NotAllowed
            | Cause::NotSetUp
            | Cause::NotHealthy
            | Cause::EndNotProved
    )
}

/// The key of the request for the next server, new for each one that the job had.
fn key_of_next(job: &Job) -> String {
    format!("{}-{}", job.id, job.before.len())
}

/// What is left of the most. Nothing when it is used up.
fn less(most: Usd, spent: Usd) -> Option<Usd> {
    let left = most.micros().checked_sub(spent.micros())?;
    (left > 0).then(|| Usd::from_micros(left))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A computer that is offline for an hour has asked for nothing, and a job must not end for that.
    #[test]
    fn only_a_clear_no_counts_as_a_failed_start() {
        for cause in [Cause::Unreachable, Cause::CannotTell, Cause::RateLimited] {
            assert!(!is_a_no(cause), "{}", cause.name());
        }
        assert!(is_a_no(Cause::NoCapacity) && is_a_no(Cause::EndNotProved));
    }

    /// All servers of a job share one most, so what the first cost is gone for the second.
    #[test]
    fn the_most_is_for_all_servers_together() {
        let usd = |micros| Usd::from_micros(micros);
        assert_eq!(less(usd(5_000_000), usd(1_200_000)), Some(usd(3_800_000)));
        assert_eq!(less(usd(5_000_000), usd(5_000_000)), None);
        assert_eq!(less(usd(5_000_000), usd(5_000_001)), None);
    }
}
