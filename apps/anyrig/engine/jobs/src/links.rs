//! The saves and the results of a job in a bucket of its server's own account. The server gets signed addresses
//! and no login. An address reads or writes one object until a time, so nothing else in the bucket is reached.

use anyrig_access::{Gate, PIECE, SAYS_ENDED, SavePlace, Saver, Wire, object};
use anyrig_provider_contract::{Buckets, Object, OwnEnd, Provider, Way};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    words::clean,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    SAVE_EVERY, SAVE_MOST, fetch,
    job::{Job, JobState},
    table,
    ways::Jobs,
};

/// How long an address works at most. A longer one is refused by some providers.
const LONGEST: SignedDuration = SignedDuration::from_hours(12);
/// New ones go to the server from this long before the old ones end.
const EARLY: SignedDuration = SignedDuration::from_hours(6);

impl Jobs {
    /// Refuses a bucket that others can read, because the work of a job may be anything. It refuses one too that this
    /// login may not list, because then nobody could find a save again, tell that there is none, or delete it.
    pub(crate) async fn are_fit(
        &self,
        provider: &str,
        profile: &str,
        wanted: [Option<&str>; 2],
    ) -> Result<(), Refusal> {
        for bucket in wanted.into_iter().flatten() {
            let provider = self.provider(provider, profile)?;
            let buckets = buckets(&*provider)?;
            let is_private = buckets.is_private(bucket).await;
            if !is_private.map_err(Refusal::from)? {
                return Err(Refusal::new(
                    Cause::NotAllowed,
                    format!(
                        "The provider does not show that bucket {} is closed to others, so no work goes into it",
                        clean(bucket)
                    ),
                    "Close it to the public there, or save here with --save-to here",
                ));
            }
            find(buckets, bucket, "anyrig").await?;
        }
        Ok(())
    }

    /// Gives the server what it needs to save by itself.
    pub(crate) async fn give_saver(&self, job: &mut Job, record: &Record) -> Result<(), Refusal> {
        if job.save.is_none() && job.results.is_none() {
            return Ok(());
        }
        let server = record
            .server()
            .ok_or_else(|| Refusal::internal("A job runs on no server"))?;
        let end = server.reserved_end;
        let most = job.save.as_ref().map_or(SAVE_MOST, |plan| plan.most_bytes);
        let provider = self.provider(&record.account.provider, &record.account.profile)?;
        let until = end.min(self.now() + LONGEST);
        let mut wires = Vec::new();
        let mut first_end = until;
        if let Some(bucket) = save_bucket(job) {
            let buckets = buckets(&*provider)?;
            let goes_on = job.state == JobState::Starting && !job.before.is_empty();
            for place in [SavePlace::A, SavePlace::B] {
                let all = Place {
                    buckets,
                    bucket,
                    job: &job.id,
                    place,
                    until,
                };
                first_end = first_end.min(all.wires(Gate::Sends, most, &mut wires).await?);
                // Only the bucket's own list says for certain that a save is not there. A refusal on the server
                // could mean either, and a job that begins from zero writes over what it had.
                if goes_on && find(buckets, bucket, &key(&job.id, place, None)).await? {
                    first_end = first_end.min(all.wires(Gate::Brings, most, &mut wires).await?);
                }
            }
            // This one lies beside the two places, and only its name counts.
            let all = Place {
                buckets,
                bucket,
                job: &job.id,
                place: SavePlace::A,
                until,
            };
            let (key, name) = (ended_key(&job.id), SAYS_ENDED.to_owned());
            first_end = first_end.min(all.wire(Way::Put, &key, name, &mut wires).await?);
        }
        if let Some(results) = &job.results {
            let all = Place {
                buckets: buckets(&*provider)?,
                bucket: &results.bucket,
                job: &job.id,
                place: SavePlace::Results,
                until,
            };
            first_end = first_end.min(all.wires(Gate::Sends, most, &mut wires).await?);
        }
        let wanted: Vec<_> = job.pulls.iter().map(|one| one.from.clone()).collect();
        // Turning itself off ends a server only where the provider ends one that is off. Elsewhere it would
        // bill on and look ended.
        let turns_off = job.ends_server && provider.abilities().own_end == OwnEnd::ByTimerInside;
        let saver = Saver {
            job: &job.id,
            paths: job.save.as_ref().map_or(&[], |plan| &plan.paths),
            every: job.save.as_ref().map_or(SAVE_EVERY, |plan| plan.every),
            most,
            end,
            results: job.results.as_ref().map(|_| wanted.as_slice()),
            turns_off,
            wires: &wires,
            until: first_end,
        };
        self.host(record).give_saver(&saver).await?;
        job.saves_until = (!wires.is_empty()).then_some(first_end);
        job.saves_end = Some(end);
        Ok(())
    }

    /// Brings new addresses in time, and a new end after the server was extended.
    pub(crate) async fn give_saver_again(
        &self,
        job: &mut Job,
        record: &Record,
    ) -> Result<(), Refusal> {
        let Some(end) = record.server().map(|server| server.reserved_end) else {
            return Ok(());
        };
        let is_old = job
            .saves_until
            .is_some_and(|until| until < end.min(self.now() + EARLY));
        if !is_old && job.saves_end.is_none_or(|known| known == end) {
            return Ok(());
        }
        self.give_saver(job, record).await?;
        self.keep(job)
    }

    /// Whether the server said that the results are in the bucket, whole.
    pub(crate) fn are_results_there(&self, job: &Job) -> Result<bool, Refusal> {
        let saves = table::saves(&self.store, &job.id)?;
        Ok(saves
            .iter()
            .any(|save| save.place == "r" && save.is_whole()))
    }

    /// The same by the bucket's own word, for a server that is gone. Its mark is written last.
    pub(crate) async fn find_results(&self, job: &Job, record: &Record) -> Result<bool, Refusal> {
        let Some(results) = &job.results else {
            return Ok(false);
        };
        if self.are_results_there(job)? {
            return Ok(true);
        }
        let provider = self.provider(&record.account.provider, &record.account.profile)?;
        let whole = key(&job.id, SavePlace::Results, None);
        // The mark of a copy that only began is one short line, and a whole one names at least one piece.
        let mark = object_of(buckets(&*provider)?, &results.bucket, &whole).await?;
        Ok(mark.is_some_and(|mark| mark.bytes > BEGUN))
    }

    /// What the buckets of a job say about it, for a server that is gone.
    pub(crate) async fn ask_buckets(&self, job: &Job, record: &Record) -> Result<Told, Refusal> {
        let mut told = Told::default();
        if job.results.is_none() && save_bucket(job).is_none() {
            return Ok(told);
        }
        let provider = self.provider(&record.account.provider, &record.account.profile)?;
        let buckets = buckets(&*provider)?;
        if let Some(results) = &job.results {
            let mark = key(&job.id, SavePlace::Results, None);
            // The server sends them only once the job has ended, and their mark goes first.
            told.has_ended = find(buckets, &results.bucket, &mark).await?;
        }
        if let Some(bucket) = save_bucket(job) {
            let (below, ended) = (saves_of(&job.id), ended_key(&job.id));
            let mut next = None;
            loop {
                let page = buckets.objects(bucket, &below, next.as_deref()).await;
                let page = page.map_err(Refusal::from)?;
                for one in &page.items {
                    if one.key == ended {
                        told.has_ended = true;
                    } else {
                        told.saved_at = told.saved_at.max(one.changed_at);
                    }
                }
                next = page.next;
                if next.is_none() {
                    break;
                }
            }
        }
        Ok(told)
    }

    /// Deletes the saves of a job, and nothing else: only what lies under the job's own ID. While its server may
    /// still send some it refuses, because nobody would know of what comes afterwards, and it would bill on.
    pub async fn delete_saves(&self, job: &Job) -> Result<(), Refusal> {
        fetch::remove(&self.home.root().join("saves").join(job.id.as_str()))?;
        if let Some(bucket) = save_bucket(job)
            && let Some(server) = job.servers().last()
        {
            let record = self.server(server)?;
            if record.is_open() && !self.host(&record).stop_saves(&job.id).await? {
                return Err(Refusal::new(
                    Cause::Busy,
                    format!(
                        "The server still sends a save of job {}, so none of them is deleted yet",
                        job.id
                    ),
                    "Look again in a few minutes: anyrig jobs",
                ));
            }
            let provider = self.provider(&record.account.provider, &record.account.profile)?;
            let buckets = buckets(&*provider)?;
            let below = saves_of(&job.id);
            loop {
                let page = buckets
                    .objects(bucket, &below, None)
                    .await
                    .map_err(Refusal::from)?;
                let ours = page.items.iter().filter(|one| one.key.starts_with(&below));
                let mut deleted = 0;
                for object in ours {
                    buckets
                        .delete_object(bucket, &object.key)
                        .await
                        .map_err(Refusal::from)?;
                    deleted += 1;
                }
                if deleted == 0 {
                    break;
                }
            }
        }
        table::forget_saves(&self.store, &job.id)
    }
}

/// The size that the mark of an unfinished copy never passes.
const BEGUN: u64 = 48;

/// What the buckets of a job say.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Told {
    /// The server said so there.
    pub(crate) has_ended: bool,
    /// When something of a save came last. A server saves only while the job runs.
    pub(crate) saved_at: Option<Timestamp>,
}

pub(crate) fn save_bucket(job: &Job) -> Option<&str> {
    job.save.as_ref()?.bucket()
}

/// The object with exactly this name, by the bucket's own list.
async fn object_of(
    buckets: &dyn Buckets,
    bucket: &str,
    key: &str,
) -> Result<Option<Object>, Refusal> {
    let page = buckets
        .objects(bucket, key, None)
        .await
        .map_err(Refusal::from)?;
    Ok(page.items.into_iter().find(|one| one.key == key))
}

async fn find(buckets: &dyn Buckets, bucket: &str, key: &str) -> Result<bool, Refusal> {
    Ok(object_of(buckets, bucket, key).await?.is_some())
}

fn buckets(provider: &dyn Provider) -> Result<&dyn Buckets, Refusal> {
    provider.buckets().ok_or_else(|| {
        Refusal::new(
            Cause::Unsupported,
            "anyrig cannot use the buckets of that provider",
            "Save here with --save-to here",
        )
    })
}

fn key(job: &RecordId, place: SavePlace, piece: Option<u32>) -> String {
    let object = object(piece);
    match place {
        SavePlace::Results => format!("anyrig/results/{job}/{object}"),
        _ => format!("{}{}/{object}", saves_of(job), place.name()),
    }
}

fn saves_of(job: &RecordId) -> String {
    format!("anyrig/saves/{job}/")
}

/// It is there once the job has ended, whatever its code.
fn ended_key(job: &RecordId) -> String {
    saves_of(job) + "ended"
}

/// One place of a job in a bucket.
struct Place<'p> {
    buckets: &'p dyn Buckets,
    bucket: &'p str,
    job: &'p RecordId,
    place: SavePlace,
    until: Timestamp,
}

impl Place<'_> {
    /// Makes an address for the mark and for each piece that a save of this size can have, and says when the
    /// first of them ends.
    async fn wires(
        &self,
        gate: Gate,
        most: u64,
        into: &mut Vec<Wire>,
    ) -> Result<Timestamp, Refusal> {
        let pieces = u32::try_from(most.div_ceil(PIECE))
            .unwrap_or(u32::MAX)
            .min(9999);
        let way = match gate {
            Gate::Sends => Way::Put,
            Gate::Brings => Way::Get,
        };
        let mut first = self.until;
        for piece in std::iter::once(None).chain((1..=pieces).map(Some)) {
            let (key, name) = (
                key(self.job, self.place, piece),
                self.place.wire(gate, piece),
            );
            first = first.min(self.wire(way, &key, name, into).await?);
        }
        Ok(first)
    }

    /// The address for one object, under the name that the server knows it by.
    async fn wire(
        &self,
        way: Way,
        key: &str,
        name: String,
        into: &mut Vec<Wire>,
    ) -> Result<Timestamp, Refusal> {
        let link = self.buckets.link(self.bucket, key, way, self.until).await;
        let link = link.map_err(Refusal::from)?;
        into.push(Wire {
            name,
            url: link.url,
            headers: link.headers,
        });
        Ok(link.until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever is deleted later is found by this name, so no other job and no file of a person lies below it.
    #[test]
    fn every_object_lies_under_the_id_of_its_job() {
        let id: RecordId = "01JGFJJZ00000000000000000A".parse().unwrap();
        assert_eq!(
            key(&id, SavePlace::B, Some(7)),
            format!("anyrig/saves/{id}/b/0007")
        );
        assert_eq!(
            key(&id, SavePlace::Results, None),
            format!("anyrig/results/{id}/whole")
        );
        assert!(ended_key(&id).starts_with(&saves_of(&id)));
    }

    /// The first line of a mark, as `save.sh` writes it, even with the longest number.
    #[test]
    fn a_copy_that_only_began_does_not_count_as_whole() {
        let begun = format!("anyrig-save 1\nbegun {}\n", u64::MAX);
        assert!(begun.len() as u64 <= BEGUN);
    }
}
