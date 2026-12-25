//! What the saves and the results of a job cost in traffic on their way out of its server.
//!
//! - All that they can cost until the server's end counts against the caps from the beginning, because they go out
//!   without this computer. Each look lowers that to what the server says it has sent and what can still follow.
//! - Between a server and a bucket in one region of one provider nothing costs anything. Where nobody says what the
//!   traffic costs, no cap can count it, and the plan says so.

use anyrig_access::{SavePlace, SaveSeen};
use anyrig_actions::kept::copy::{out_of_bucket, out_of_server};
use anyrig_lifecycle::JobSends;
use anyrig_provider_contract::Object;
use anyrig_storage::Leaves;
use anyrig_store::Row;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    record::Record,
    server::{SavesCost, Sends},
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    SAVE_MOST,
    job::{Job, JobState},
    links::name_of,
    made::Begin,
    plan::{InBucket, SavePlan},
    table,
    ways::Jobs,
};

/// What went out of the server that a job is on now, and at which price.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sending {
    /// What a GiB costs on its way to the bucket for the saves. Nothing when nobody knows it.
    pub save_each: Option<Usd>,
    /// The same for the results.
    pub results_each: Option<Usd>,
    /// What all of it has cost, by the last word of the server.
    pub cost: Usd,
    /// The number of the last save that is in that.
    pub number: u64,
    /// When the last results in it were sent, by the server's clock.
    #[schemars(with = "Option<String>")]
    pub results_at: Option<Timestamp>,
}

/// How many saves a server can send in this time: each one that is due, one when its provider announces that it takes
/// the server back, and one shortly before its end.
fn saves_in(time: SignedDuration, plan: &SavePlan) -> u64 {
    let due = time.as_secs().max(0) / plan.every.as_secs().max(1);
    u64::try_from(due).unwrap_or(u64::MAX).saturating_add(2)
}

/// The most that all saves of this time hold.
fn bytes_in(time: SignedDuration, plan: &SavePlan) -> u64 {
    saves_in(time, plan).saturating_mul(plan.most_bytes)
}

/// The most that the results hold.
fn results_most(save: Option<&SavePlan>) -> u64 {
    save.map_or(SAVE_MOST, |plan| plan.most_bytes)
}

fn add(one: Usd, other: Usd) -> Usd {
    one.checked_add(other).unwrap_or(Usd::from_micros(u64::MAX))
}

impl Sending {
    /// Counts what the server says that it has sent and that is not in here yet. One that broke off can have sent as
    /// much as a whole one, and so can one that the server does not tell of any more.
    fn hears(&mut self, seen: &[SaveSeen], save: Option<&SavePlan>) {
        let most = results_most(save);
        for one in seen {
            let bytes = if one.is_whole() { one.bytes } else { most };
            let each = if one.place == SavePlace::Results.name() {
                if self.results_at.is_some_and(|at| one.made_at <= at) {
                    continue;
                }
                self.results_at = Some(one.made_at);
                self.results_each.map(|each| each.per_gib_for(bytes))
            } else {
                if one.number <= self.number {
                    continue;
                }
                let missed = one.number - self.number - 1;
                self.number = one.number;
                let bytes = bytes.saturating_add(missed.saturating_mul(most));
                self.save_each.map(|each| each.per_gib_for(bytes))
            };
            self.cost = add(self.cost, each.unwrap_or_default());
        }
    }

    /// What one more save can cost, and all of an hour.
    fn rate(&self, job: &Job) -> (Usd, Usd) {
        let Some((plan, each)) = job.save.as_ref().zip(self.save_each) else {
            return Default::default();
        };
        let each = each.per_gib_for(plan.most_bytes);
        let every = plan.every.as_secs().max(1).unsigned_abs();
        let hour = u128::from(each.micros()) * 3600;
        let hour = u64::try_from(hour.div_ceil(u128::from(every)));
        (each, Usd::from_micros(hour.unwrap_or(u64::MAX)))
    }

    /// The most that can still follow while the job runs for this time. Without one it runs no more.
    fn can_follow(&self, job: &Job, runs: Option<SignedDuration>) -> Usd {
        let saves = job.save.as_ref().zip(self.save_each).zip(runs);
        let saves = saves.map(|((plan, each), time)| each.per_gib_for(bytes_in(time, plan)));
        // Only a job that ended by itself sends them.
        let is_coming = !job.state.is_over() || job.state == JobState::Ended;
        let results = job.results.as_ref();
        let results = results.filter(|its| is_coming && !its.are_there);
        let results = results.and(self.results_each);
        let results = results.map(|each| each.per_gib_for(results_most(job.save.as_ref())));
        add(saves.unwrap_or_default(), results.unwrap_or_default())
    }
}

/// What it has cost, with nothing to follow.
fn whole(cost: Usd) -> SavesCost {
    SavesCost {
        so_far: cost,
        most: cost,
        ..SavesCost::default()
    }
}

/// The price of a GiB, and nothing when nobody knows it.
fn price(leaves: Leaves) -> Option<Usd> {
    match leaves {
        Leaves::Free => Some(Usd::ZERO),
        Leaves::At(each) => Some(each),
        Leaves::NotKnown => None,
    }
}

impl Jobs<'_> {
    /// What the saves and the results of a new job can send from a server that runs this long. Nothing for a job that
    /// sends none.
    pub fn sends(&self, begin: &Begin, time: SignedDuration) -> Result<Option<JobSends>, Refusal> {
        let Some(job) = &begin.id else {
            return Ok(None);
        };
        self.sends_to(job, begin.save.as_ref(), begin.results_to.as_ref(), time)
    }

    /// The same for the next server of a job.
    pub(crate) fn next_sends(
        &self,
        job: &Job,
        time: SignedDuration,
    ) -> Result<Option<JobSends>, Refusal> {
        let results = job.results.as_ref().map(|its| &its.bucket);
        self.sends_to(&job.id, job.save.as_ref(), results, time)
    }

    fn sends_to(
        &self,
        job: &RecordId,
        save: Option<&SavePlan>,
        results: Option<&InBucket>,
        time: SignedDuration,
    ) -> Result<Option<JobSends>, Refusal> {
        let saves = save.and_then(|plan| Some((plan.bucket()?, bytes_in(time, plan))));
        let results = results.map(|bucket| (bucket, results_most(save)));
        let mut to = Vec::new();
        for (bucket, bytes) in saves.into_iter().chain(results) {
            let Some(Row::Sound(record)) = self.engine.store.get(&bucket.id)? else {
                continue;
            };
            to.extend(record.kept().map(|kept| Sends {
                provider: record.account.provider.clone(),
                region: kept.region.clone(),
                bytes,
            }));
        }
        let job = job.clone();
        Ok((!to.is_empty()).then_some(JobSends { job, to }))
    }

    /// Finds out what the traffic from this server costs, and counts all that the job can send from there until its
    /// end. It comes before the server gets an address, and refuses when a cap has no room.
    pub(crate) async fn count_from_here(
        &self,
        job: &mut Job,
        record: &Record,
    ) -> Result<(), Refusal> {
        let mut sending = Sending::default();
        if let Some(bucket) = job.save.as_ref().and_then(SavePlan::bucket) {
            let (bucket, _) = self.surely_opened(&bucket.id)?;
            sending.save_each = price(out_of_server(self.engine, record, &bucket).await?);
        }
        if let Some(results) = &job.results {
            let (bucket, _) = self.surely_opened(&results.bucket.id)?;
            sending.results_each = price(out_of_server(self.engine, record, &bucket).await?);
        }
        job.sending = sending;
        self.count_until_the_end(job, record)
    }

    /// The same after the server got a later end.
    pub(crate) fn count_until_the_end(&self, job: &Job, record: &Record) -> Result<(), Refusal> {
        let costs = self.can_cost(job, record);
        if costs.most == Usd::ZERO {
            return self.write_sent(job, &record.id, costs);
        }
        let provider = self.provider_of(record)?;
        let keeping = self.engine.keeping(&*provider);
        keeping.count_saves(&record.id, &job.id, costs)
    }

    /// What it has cost until now, and what can still follow before the server's end. A server of the person's own has
    /// none, and what it sends costs nothing.
    fn can_cost(&self, job: &Job, record: &Record) -> SavesCost {
        let end = record.server().map(|server| server.reserved_end);
        let runs = end.map(|end| end.duration_since(self.now()));
        let runs = runs.filter(|_| !job.state.is_over());
        let so_far = job.sending.cost;
        let (each, per_hour) = runs.map_or_else(Default::default, |_| job.sending.rate(job));
        SavesCost {
            so_far,
            most: add(so_far, job.sending.can_follow(job, runs)),
            each,
            per_hour,
        }
    }

    /// Counts what the server has just said. What it has sent is on the bill, so nothing is refused here.
    pub(crate) fn count_what_it_says(
        &self,
        job: &mut Job,
        record: &Record,
        seen: &[SaveSeen],
    ) -> Result<(), Refusal> {
        job.sending.hears(seen, job.save.as_ref());
        self.write_sent(job, &record.id, self.can_cost(job, record))
    }

    /// The server is gone. What it can have sent since somebody saw it last stays counted, because nobody can ask it any
    /// more. Doing it twice counts it once.
    pub(crate) fn count_a_gone_one(&self, job: &mut Job, record: &Record) -> Result<(), Refusal> {
        let server = record.server();
        let gone_at = server.and_then(|server| server.gone_at);
        let last = job.seen_at.max(server.and_then(|its| its.started_at));
        let until = job.ended_at.into_iter().chain(gone_at).min();
        let unseen = until
            .zip(last)
            .map(|(until, last)| until.duration_since(last));
        let unseen = unseen.filter(|time| *time > SignedDuration::ZERO || !job.state.is_over());
        let more = job.sending.can_follow(job, unseen);
        job.sending = Sending {
            cost: add(job.sending.cost, more),
            ..Sending::default()
        };
        self.write_sent(job, &record.id, whole(job.sending.cost))
    }

    /// Nothing is sent from here any more.
    pub(crate) fn count_the_last(&self, job: &Job) -> Result<(), Refusal> {
        match &job.server {
            Some(server) => self.write_sent(job, server, whole(job.sending.cost)),
            None => Ok(()),
        }
    }

    /// No job ever ran on this server, so nothing was sent from there.
    pub(crate) fn count_none(&self, job: &Job, server: &RecordId) -> Result<(), Refusal> {
        self.write_sent(job, server, SavesCost::default())
    }

    fn write_sent(&self, job: &Job, server: &RecordId, costs: SavesCost) -> Result<(), Refusal> {
        if job.results.is_none() && job.save.as_ref().and_then(SavePlan::bucket).is_none() {
            return Ok(());
        }
        let store = &self.engine.store;
        store.write(|change| change.put_saves_sent(server, &job.id, costs).map(drop))
    }

    /// Refuses when a cap has no room for bringing the last save to a server at this place, before anybody pays for
    /// that server.
    pub(crate) async fn can_go_back(&self, job: &Job, to: (&str, &str)) -> Result<(), Refusal> {
        let Some(bucket) = job.save.as_ref().and_then(SavePlan::bucket) else {
            return Ok(());
        };
        let saves = table::saves(&self.engine.store, &job.id)?;
        let saves = saves.iter().filter(|save| save.is_whole());
        let largest = saves.filter(|save| matches!(save.place.as_str(), "a" | "b"));
        let bytes = largest.map(|save| save.bytes).max().unwrap_or(0);
        let (record, provider) = self.surely_opened(&bucket.id)?;
        let costs = out_of_bucket(self.engine, &record, Some(to))
            .await?
            .costs(bytes);
        let keeping = self.engine.keeping(&*provider);
        let room = keeping.count_reading(&bucket.id, None, (String::new(), bytes), costs);
        room.map_err(|why| Refusal {
            message: format!(
                "The next server would read the last save out of its bucket, which costs traffic. {}",
                why.message
            ),
            ..why
        })
    }

    /// Counts what the server reads back from the bucket. It takes the newest whole save, and nobody here knows which
    /// one that is, so the larger one counts.
    pub(crate) async fn count_going_back(
        &self,
        job: &Job,
        (record, server): (&Record, &Record),
        there: &[Object],
    ) -> Result<(), Refusal> {
        let held = [SavePlace::A, SavePlace::B].map(|place| {
            let mark = name_of(place, None);
            let folder = format!("{}/", place.name());
            let its = there.iter().filter(|one| one.key.starts_with(&folder));
            let bytes = its.map(|one| one.bytes).sum::<u64>();
            if there.iter().any(|one| one.key == mark) {
                bytes
            } else {
                0
            }
        });
        let bytes = held.into_iter().max().unwrap_or(0);
        let Some(its) = server.server() else {
            return Ok(());
        };
        let to = (server.account.provider.as_str(), its.region.as_str());
        let costs = out_of_bucket(self.engine, record, Some(to))
            .await?
            .costs(bytes);
        let provider = self.provider_of(record)?;
        let keeping = self.engine.keeping(&*provider);
        let from = anyrig_storage::place_of(&job.id);
        keeping.count_reading(&record.id, Some(&server.id), (from, bytes), costs)
    }
}

#[cfg(test)]
mod tests {
    use anyrig_types::kept::GIB;

    use super::*;
    use crate::{job::Results, plan::SaveTo, testing};

    const DIME: Usd = Usd::from_micros(100_000);

    fn plan() -> SavePlan {
        SavePlan {
            paths: vec!["out".to_owned()],
            every: SignedDuration::from_mins(30),
            to: SaveTo::Bucket(bucket()),
            most_bytes: 10 * GIB,
        }
    }

    fn bucket() -> InBucket {
        InBucket {
            id: testing::id(8),
            name: "saves".to_owned(),
        }
    }

    fn seen(number: u64, place: &str, gib: u64, state: &str) -> SaveSeen {
        SaveSeen {
            number,
            place: place.to_owned(),
            made_at: testing::job().created_at + SignedDuration::from_mins(number.cast_signed()),
            bytes: gib * GIB,
            state: state.to_owned(),
        }
    }

    fn sending() -> Sending {
        Sending {
            save_each: Some(DIME),
            results_each: Some(DIME),
            ..Sending::default()
        }
    }

    fn usd(text: &str) -> Usd {
        Usd::parse(text).expect("an amount")
    }

    #[test]
    fn a_save_counts_once_however_often_the_server_tells_of_it() {
        let mut its = sending();
        let first = [seen(1, "a", 1, "whole"), seen(2, "b", 3, "changed")];
        its.hears(&first, Some(&plan()));
        its.hears(&first, Some(&plan()));
        assert_eq!((its.cost, its.number), (usd("0.4"), 2));
        // Number 3 is not told of any more, and number 4 broke off. Each can have sent as much as one may hold.
        its.hears(
            &[seen(2, "b", 3, "whole"), seen(4, "b", 0, "it broke off")],
            Some(&plan()),
        );
        assert_eq!(its.cost, usd("2.4"));
        its.hears(&[seen(9, "r", 2, "whole")], Some(&plan()));
        its.hears(&[seen(9, "r", 2, "whole")], Some(&plan()));
        assert_eq!((its.cost, its.number), (usd("2.6"), 4));
    }

    /// Money is set aside for all that can come, and given back as it turns out that less came.
    #[test]
    fn what_can_follow_goes_down_with_the_time_and_ends_with_the_job() {
        let mut job = testing::job();
        job.save = Some(plan());
        job.results = Some(Results {
            bucket: bucket(),
            are_there: false,
        });
        let its = sending();
        let hours = |hours| its.can_follow(&job, Some(SignedDuration::from_hours(hours)));
        // Two saves an hour, two more that nobody can foresee, and the results, of 10 GiB each.
        assert_eq!((hours(2), hours(0)), (usd("7"), usd("3")));
        job.state = JobState::Ended;
        assert_eq!(its.can_follow(&job, None), usd("1"));
        job.state = JobState::Stopped;
        assert_eq!(its.can_follow(&job, None), Usd::ZERO);
    }

    #[test]
    fn a_price_that_nobody_knows_is_counted_nowhere() {
        let mut job = testing::job();
        job.save = Some(plan());
        let mut its = Sending::default();
        its.hears(&[seen(1, "a", 5, "whole")], job.save.as_ref());
        let follow = its.can_follow(&job, Some(SignedDuration::from_hours(2)));
        assert_eq!((its.cost, follow), (Usd::ZERO, Usd::ZERO));
    }
}
