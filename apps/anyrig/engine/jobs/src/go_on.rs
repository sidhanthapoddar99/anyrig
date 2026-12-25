//! The next server of a job that lost its own. It starts under the most and the longest time that a person set
//! for all of them, and under every cap, like any other server.

use std::path::Path;

use anyrig_base::steps;
use anyrig_caps::{Book, Cost, Money, sum};
use anyrig_config::{Config, Place};
use anyrig_lifecycle::{Request, SHORTEST, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    server::{Capacity, EndedHow},
};
use jiff::SignedDuration;

use crate::{
    job::{Job, JobState},
    plan::{Again, NextServer, Paid},
    ways::Jobs,
};

/// How long it waits after the provider had none, or after a server that did not come up.
const PAUSE: SignedDuration = SignedDuration::from_mins(10);
/// How long it waits after a try that nobody was paid for.
const SOON: SignedDuration = SignedDuration::from_mins(1);
/// After this many servers in a row that were taken back, `any` stops trying Spot.
const TAKEN: usize = 2;

impl Jobs {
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
        let next = match self.what_is_next(job, &again).await? {
            Next::Server(next) => next,
            Next::No(state, why) => {
                job.state = state;
                job.why = Some(why);
                return self.close(job).await;
            }
        };
        steps::reached("job.next-recorded");
        let request = Request {
            name: again.name.clone(),
            description: again.description.clone(),
            project: again.project.clone(),
            labels: again.labels.clone(),
            profile: again.account.profile.clone(),
            server_type: again.server_type.clone(),
            region: again.region.clone(),
            capacity: next.capacity,
            time: next.time,
            max_usd: Some(next.max_usd),
            key: Some(key_of_next(job)),
        };
        let config = self.config_of(&again)?;
        let provider = self.provider(&again.account.provider, &again.account.profile)?;
        let life = self.life(&config, &*provider);
        let stop = Stop::default();
        let started = if again.paid == Paid::Any && next.capacity == Capacity::Spot {
            let started = life.start_any(&request, &stop).await;
            started.map(|its| its.started)
        } else {
            life.start_until(&request, &stop).await
        };
        match started {
            Ok(started) => {
                job.server = Some(started.record.id.clone());
                job.state = JobState::Starting;
                job.why = None;
                self.change(job, |again| (again.next, again.next_try) = (None, None))?;
                steps::reached("job.next-started");
                self.set_up(job, &started.record).await
            }
            // The provider said that nothing started, so the next try may ask for something else.
            Err(why) if matches!(why.cause, Cause::NoCapacity | Cause::QuotaFull) => {
                let at = self.now() + PAUSE;
                self.change(job, |again| {
                    (again.next, again.next_try) = (None, Some(at));
                })?;
                Err(why)
            }
            Err(why) if why.cause == Cause::CapReached => {
                job.state = JobState::OutOfMoney;
                job.why = Some(why.message);
                self.change(job, |again| again.next = None)?;
                self.close(job).await
            }
            // A server may be running, and then the same request is asked again and gives that one back. One that
            // came up and was ended again was paid for, so the try after it waits longer.
            Err(why) => {
                let servers = job.before.len();
                self.count_next(job)?;
                let pause = if job.before.len() > servers {
                    PAUSE
                } else {
                    SOON
                };
                let at = self.now() + pause;
                self.change(job, |again| again.next_try = Some(at))?;
                Err(why)
            }
        }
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
            let provider = self.provider(&record.account.provider, &record.account.profile)?;
            self.life(&self.config, &*provider)
                .recover_one(&record.id)
                .await?;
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
        let mut all = self.store.list(false)?.sound;
        all.retain(|record| {
            let request = record.server().and_then(|server| server.request.as_ref());
            record.requester == self.node && request.is_some_and(|its| its.key == key)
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
        let names = self.ways.names;
        let config = Config::read(&self.home.config(), names)?;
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
        let capacity = match again.paid {
            Paid::OnDemand => Capacity::OnDemand,
            Paid::Spot => Capacity::Spot,
            Paid::Any if self.was_taken_back_often(&job.before)? => Capacity::OnDemand,
            Paid::Any => Capacity::Spot,
        };
        Ok(Next::Server(NextServer {
            // Whole minutes, so that the same request reads the same after it was written down.
            time: SignedDuration::from_mins(again.time.min(left).as_mins()),
            max_usd,
            capacity,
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
        let records = self.store.list(false)?;
        let book = Book::open(&records, &[], &self.config, self.now(), self.zone())?;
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

    /// All servers of a job share one most, so what the first cost is gone for the second.
    #[test]
    fn the_most_is_for_all_servers_together() {
        let usd = |micros| Usd::from_micros(micros);
        assert_eq!(less(usd(5_000_000), usd(1_200_000)), Some(usd(3_800_000)));
        assert_eq!(less(usd(5_000_000), usd(5_000_000)), None);
        assert_eq!(less(usd(5_000_000), usd(5_000_001)), None);
    }
}
