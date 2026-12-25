//! The saves and the results of a job in a bucket. The server gets signed addresses and no login. An address reads or
//! writes one object until a time, so nothing else in the bucket is reached. Where everything lies, what it counts
//! under the caps and how it is deleted belongs to the storage.

use std::collections::BTreeMap;

use anyrig_access::{Gate, PIECE, SAYS_ENDED, SavePlace, Saver, Wire, object};
use anyrig_actions::kept::find;
use anyrig_provider_contract::{OwnEnd, Provider, Way};
use anyrig_storage::Wanted;
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::What,
    record::Record,
    words::clean,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    SAVE_EVERY, SAVE_MOST, fetch,
    job::{Job, JobState},
    made::Begin,
    plan::{InBucket, SavePlan},
    table,
    ways::Jobs,
};

/// How long an address works at most. A longer one is refused by some providers.
const LONGEST: SignedDuration = SignedDuration::from_hours(12);
/// New ones go to the server from this long before the old ones end.
const EARLY: SignedDuration = SignedDuration::from_hours(6);
/// What the marks of the saves can add beside their pieces.
const MARKS: u64 = 1024 * 1024;

/// How much a job can add to each of its buckets. Two saves take turns, and the results come beside them.
fn most_in(save: Option<&SavePlan>, results: Option<&InBucket>) -> BTreeMap<RecordId, u64> {
    let mut all = BTreeMap::<_, u64>::new();
    let mut add = |bucket: &InBucket, bytes: u64| {
        let sum = all.entry(bucket.id.clone()).or_insert(MARKS);
        *sum = sum.saturating_add(bytes);
    };
    let most = save.map_or(SAVE_MOST, |plan| plan.most_bytes);
    if let Some(bucket) = save.and_then(SavePlan::bucket) {
        add(bucket, most.saturating_mul(2));
    }
    if let Some(bucket) = results {
        add(bucket, most);
    }
    all
}

/// A bucket, with the login that opens it.
type Opened = (Record, Box<dyn Provider>);

/// What is asked for in one bucket: the name that the server knows an address by, and the object.
type Asked = Vec<(String, Wanted)>;

/// An address for the mark, and one for each piece that a save of this size can have.
fn wires(place: SavePlace, gate: Gate, most: u64, into: &mut Asked) {
    let pieces = u32::try_from(most.div_ceil(PIECE)).unwrap_or(u32::MAX);
    let way = match gate {
        Gate::Sends => Way::Put,
        Gate::Brings => Way::Get,
    };
    for piece in std::iter::once(None).chain((1..=pieces.min(9999)).map(Some)) {
        let name = name_of(place, piece);
        into.push((place.wire(gate, piece), Wanted { way, name }));
    }
}

/// The name of an object below the place of its job.
pub(crate) fn name_of(place: SavePlace, piece: Option<u32>) -> String {
    format!("{}/{}", place.name(), object(piece))
}

/// It is there once the job has ended, whatever its code.
pub(crate) const ENDED: &str = "ended";

impl Jobs<'_> {
    /// The bucket that a person means, by its name or its ID.
    pub fn bucket(&self, word: &str) -> Result<InBucket, Refusal> {
        let word = word.strip_prefix("bucket:").unwrap_or(word);
        let found = find::one(self.engine, What::Bucket, word)?;
        if !found.open {
            return Err(Refusal::new(
                Cause::NotFound,
                format!("Bucket {} is gone", clean(&found.called())),
                "Make another one: anyrig bucket make <name> --for saves",
            ));
        }
        let record = found.on_record()?;
        Ok(InBucket {
            id: record.id,
            name: record.name,
        })
    }

    /// The bucket with its provider. Nothing once it is deleted, because all saves went with it.
    pub(crate) fn opened(&self, id: &RecordId) -> Result<Option<Opened>, Refusal> {
        let record = match self.engine.store.get(id)? {
            Some(Row::Sound(record)) if record.is_open() => *record,
            Some(Row::Sound(_)) | None => return Ok(None),
            Some(Row::Damaged(_)) => {
                return Err(Refusal::new(
                    Cause::RecordDamaged,
                    format!("The record of bucket {id} cannot be read"),
                    "Update anyrig if a newer one wrote it: anyrig update",
                ));
            }
        };
        let provider = self.provider_of(&record)?;
        Ok(Some((record, provider)))
    }

    pub(crate) fn surely_opened(&self, id: &RecordId) -> Result<Opened, Refusal> {
        self.opened(id)?.ok_or_else(|| {
            Refusal::new(
                Cause::NotFound,
                format!("Bucket {id} is gone, and the job was to save there"),
                "Make another one: anyrig bucket make <name> --for saves",
            )
        })
    }

    /// Refuses a bucket that cannot take what this job saves until then, and one whose growth passes a cap. Without a
    /// job nobody pays for a server yet, and nothing is set aside.
    async fn have_room(
        &self,
        all: BTreeMap<RecordId, u64>,
        job: Option<&RecordId>,
        until: Option<Timestamp>,
    ) -> Result<(), Refusal> {
        for (id, adds) in all {
            let (record, provider) = self.surely_opened(&id)?;
            let keeping = self.engine.keeping(&*provider);
            keeping.takes_saves(&record, until).await?;
            keeping.expect_saves(&id, job, adds)?;
        }
        Ok(())
    }

    /// The same before anybody pays for a server.
    pub async fn check_buckets(
        &self,
        begin: &Begin,
        until: Option<Timestamp>,
    ) -> Result<(), Refusal> {
        let all = most_in(begin.save.as_ref(), begin.results_to.as_ref());
        self.have_room(all, None, until).await
    }

    /// The same for a job that is written down, before its server gets an address.
    pub(crate) async fn set_aside(&self, job: &Job, record: &Record) -> Result<(), Refusal> {
        let end = record.server().map(|server| server.reserved_end);
        let until = job.again.as_ref().map(|again| again.until).max(end);
        self.have_room(buckets_of(job), Some(&job.id), until).await
    }

    /// Gives the server what it needs to save by itself.
    pub(crate) async fn give_saver(&self, job: &mut Job, record: &Record) -> Result<(), Refusal> {
        if job.save.is_none() && job.results.is_none() {
            return Ok(());
        }
        // One of the person's own servers has none.
        let end = record.server().map(|server| server.reserved_end);
        let most = job.save.as_ref().map_or(SAVE_MOST, |plan| plan.most_bytes);
        let longest = self.now() + LONGEST;
        let until = end.map_or(longest, |end| end.min(longest));
        let (mut wires, mut first_end) = (Vec::new(), until);
        for id in buckets_of(job).keys() {
            let (bucket, provider) = self.surely_opened(id)?;
            let keeping = self.engine.keeping(&*provider);
            let is_there: Vec<_> = if job.state == JobState::Starting && !job.before.is_empty() {
                let all = keeping.saves_of(&bucket, &job.id).await?;
                if job
                    .save
                    .as_ref()
                    .and_then(SavePlan::bucket)
                    .is_some_and(|its| its.id == *id)
                {
                    self.count_going_back(job, (&bucket, record), &all).await?;
                }
                all.into_iter().map(|one| one.key).collect()
            } else {
                Vec::new()
            };
            let asked = asked_in(job, id, most, &is_there);
            let objects: Vec<_> = asked.iter().map(|(_, wanted)| wanted.clone()).collect();
            let links = keeping.addresses(&bucket, &job.id, &objects, until).await?;
            for ((name, _), link) in asked.into_iter().zip(links) {
                first_end = first_end.min(link.until);
                wires.push(Wire {
                    name,
                    url: link.url,
                    headers: link.headers,
                });
            }
        }
        let wanted: Vec<_> = job.pulls.iter().map(|one| one.from.clone()).collect();
        let saver = Saver {
            job: &job.id,
            paths: job.save.as_ref().map_or(&[], |plan| &plan.paths),
            every: job.save.as_ref().map_or(SAVE_EVERY, |plan| plan.every),
            most,
            end,
            results: job.results.as_ref().map(|_| wanted.as_slice()),
            turns_off: self.turns_off(job, record)?,
            wires: &wires,
            until: first_end,
        };
        self.host(record).give_saver(&saver).await?;
        job.saves_until = (!wires.is_empty()).then_some(first_end);
        job.saves_end = end;
        Ok(())
    }

    /// Whether the server ends itself once the results are in the bucket. Turning itself off ends one only where the
    /// provider ends a server that is off. Elsewhere it would bill on and look ended.
    fn turns_off(&self, job: &Job, record: &Record) -> Result<bool, Refusal> {
        if !job.ends_server || record.server().is_none() {
            return Ok(false);
        }
        Ok(self.provider_of(record)?.abilities().own_end == OwnEnd::ByTimerInside)
    }

    /// Brings new addresses in time, and a new end after the server was extended.
    pub(crate) async fn give_saver_again(
        &self,
        job: &mut Job,
        record: &Record,
    ) -> Result<(), Refusal> {
        let end = record.server().map(|server| server.reserved_end);
        let soon = self.now() + EARLY;
        let soon = end.map_or(soon, |end| end.min(soon));
        let is_old = job.saves_until.is_some_and(|until| until < soon);
        if !is_old && (job.saves_end.is_none() || job.saves_end == end) {
            return Ok(());
        }
        if job.saves_end != end {
            // More saves can come until the new end.
            self.count_until_the_end(job, record)?;
        }
        self.give_saver(job, record).await?;
        self.keep(job)
    }

    /// Whether the server said that the results are in the bucket, whole.
    pub(crate) fn are_results_there(&self, job: &Job) -> Result<bool, Refusal> {
        let saves = table::saves(&self.engine.store, &job.id)?;
        Ok(saves
            .iter()
            .any(|save| save.place == SavePlace::Results.name() && save.is_whole()))
    }

    /// Until when the bucket keeps the saves of a job. Nothing for saves on this computer.
    pub fn saves_kept_until(&self, job: &Job) -> Result<Option<Timestamp>, Refusal> {
        let Some(bucket) = job.save.as_ref().and_then(SavePlan::bucket) else {
            return Ok(None);
        };
        let Some(Row::Sound(record)) = self.engine.store.get(&bucket.id)? else {
            return Ok(None);
        };
        Ok(record.kept().map(|kept| kept.delete_on))
    }

    /// Deletes the saves of a job that needs them no more, and nothing else: only what lies under the job's own ID. Its
    /// results stay in their bucket. While its server may still send a save it refuses, because nobody would know of
    /// what comes afterwards, and it would bill on.
    pub async fn delete_saves(&self, job: &Job) -> Result<(), Refusal> {
        fetch::remove(&self.saves_folder(&job.id))?;
        let Some(bucket) = job.save.as_ref().and_then(SavePlan::bucket) else {
            return table::forget_saves(&self.engine.store, &job.id);
        };
        self.rests(job).await?;
        if let Some((record, provider)) = self.opened(&bucket.id)? {
            let place = format!("{}/", SavePlace::Results.name());
            let but = job.results.as_ref().map(|_| place.as_str());
            let keeping = self.engine.keeping(&*provider);
            keeping.delete_saves(&record, &job.id, but).await?;
        }
        table::forget_saves(&self.engine.store, &job.id)
    }

    /// Refuses while the last server of the job is still sending a save. From here on it begins none.
    async fn rests(&self, job: &Job) -> Result<(), Refusal> {
        let Some(server) = job.servers().last() else {
            return Ok(());
        };
        let record = self.server(server)?;
        if !record.is_open() || self.host(&record).stop_saves(&job.id).await? {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Busy,
            format!(
                "The server still sends a save of job {}, so none of them is deleted yet",
                job.id
            ),
            "Look again in a few minutes: anyrig jobs",
        ))
    }

    /// Nothing of the job comes into a bucket any more, so the caps count what is in there and not what could come.
    pub(crate) async fn no_more_saves(&self, job: &Job) -> Result<(), Refusal> {
        for id in buckets_of(job).keys() {
            if let Some((bucket, provider)) = self.opened(id)? {
                let keeping = self.engine.keeping(&*provider);
                keeping.no_more_saves(&bucket, &job.id).await?;
            }
        }
        Ok(())
    }
}

pub(crate) fn buckets_of(job: &Job) -> BTreeMap<RecordId, u64> {
    let results = job.results.as_ref().map(|its| &its.bucket);
    most_in(job.save.as_ref(), results)
}

/// The bucket in which the server says how the job ended.
fn tells_in(job: &Job) -> Option<&InBucket> {
    let saves = job.save.as_ref().and_then(SavePlan::bucket);
    saves.or(job.results.as_ref().map(|its| &its.bucket))
}

/// The addresses that a server gets for one bucket. `is_there` are the objects that the job has there already, for a
/// server that goes on from its saves.
fn asked_in(job: &Job, bucket: &RecordId, most: u64, is_there: &[String]) -> Asked {
    let mut asked = Vec::new();
    let is_it = |other: Option<&InBucket>| other.is_some_and(|other| other.id == *bucket);
    if is_it(job.save.as_ref().and_then(SavePlan::bucket)) {
        for place in [SavePlace::A, SavePlace::B] {
            wires(place, Gate::Sends, most, &mut asked);
            // Only the bucket's own list says for certain that a save is not there. A refusal on the server could
            // mean either, and a job that begins from zero writes over what it had.
            if is_there.contains(&name_of(place, None)) {
                wires(place, Gate::Brings, most, &mut asked);
            }
        }
    }
    if is_it(job.results.as_ref().map(|its| &its.bucket)) {
        wires(SavePlace::Results, Gate::Sends, most, &mut asked);
    }
    // In one bucket only, because the server has one address for it.
    if is_it(tells_in(job)) {
        let name = ENDED.to_owned();
        let way = Way::Put;
        asked.push((SAYS_ENDED.to_owned(), Wanted { way, name }));
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{plan::SaveTo, testing};

    fn bucket(number: u8) -> InBucket {
        InBucket {
            id: testing::id(number),
            name: "saves".to_owned(),
        }
    }

    /// Two saves and the results can lie there at the same moment, and all of that has to have room under the caps.
    #[test]
    fn what_a_job_can_add_is_counted_for_each_bucket() {
        let plan = SavePlan {
            paths: vec!["out".to_owned()],
            every: SAVE_EVERY,
            to: SaveTo::Bucket(bucket(8)),
            most_bytes: 100,
        };
        let one = most_in(Some(&plan), Some(&bucket(8)));
        assert_eq!(one.values().collect::<Vec<_>>(), [&(MARKS + 300)]);
        let two = most_in(Some(&plan), Some(&bucket(9)));
        assert_eq!(
            two.values().collect::<Vec<_>>(),
            [&(MARKS + 200), &(MARKS + 100)]
        );
        assert!(most_in(None, None).is_empty());
    }

    /// A server that goes on gets an address to read only for a save that is there, and none for the results.
    #[test]
    fn a_server_gets_addresses_for_its_own_job_and_for_what_is_there() {
        let mut job = testing::job();
        job.save = Some(SavePlan {
            paths: vec!["out".to_owned()],
            every: SAVE_EVERY,
            to: SaveTo::Bucket(bucket(8)),
            most_bytes: PIECE + 1,
        });
        let asked = asked_in(&job, &bucket(8).id, PIECE + 1, &["b/whole".to_owned()]);
        let names = |way: Way| -> Vec<_> {
            let its = asked.iter().filter(|(_, wanted)| wanted.way == way);
            its.map(|(wire, wanted)| (wire.as_str(), wanted.name.as_str()))
                .collect()
        };
        assert_eq!(
            names(Way::Get),
            [
                ("g-b-whole", "b/whole"),
                ("g-b-0001", "b/0001"),
                ("g-b-0002", "b/0002")
            ]
        );
        assert_eq!(names(Way::Put).len(), 7);
        assert!(names(Way::Put).contains(&("l-ended", "ended")));
        assert!(asked_in(&job, &bucket(9).id, 1, &[]).is_empty());
    }
}
