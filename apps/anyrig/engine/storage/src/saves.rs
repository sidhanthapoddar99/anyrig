//! What anyrig saves by itself in a bucket: the work and the results of a background job. The jobs decide what is
//! saved and when, and here it gets its place.
//!
//! - Everything of a job lies below [`SAVES`] and its own ID, and nothing else is ever listed, addressed or deleted
//!   here. The provider's rule by age holds for that place too.
//! - What a job can still add counts against the caps before its server gets the first address, and until the job is
//!   closed.

use std::{fs, path::Path};

use anyrig_access::{Carrier, Errand};
use anyrig_base::{files, steps};
use anyrig_provider_contract::{Link, Object, Way};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{SAVES, Size, UseFor},
    money::Usd,
    record::Record,
    words::clean,
};
use jiff::Timestamp;

use crate::{Keeping, copy::OPEN, kept_mut, kept_of, size::ready_bucket};

/// One object of a job: which way its address goes, and its name below the place of the job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub way: Way,
    pub name: String,
}

/// The place of a job in a bucket, with a slash at its end.
pub fn place_of(job: &RecordId) -> String {
    format!("{SAVES}{job}/")
}

impl Keeping<'_> {
    /// Refuses a bucket that nothing should be saved in, before anybody pays for a server: one for a person's files,
    /// one that others can read, one that is deleted before the work is done, and one with a rule that deletes too
    /// early. It refuses one too that this login may not list, because nobody could find or delete a save there.
    pub async fn takes_saves(
        &self,
        bucket: &Record,
        until: Option<Timestamp>,
    ) -> Result<(), Refusal> {
        let kept = kept_of(bucket)?;
        let name = clean(&bucket.name);
        if kept.use_for != Some(UseFor::Saves) {
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "Bucket {name} is for files, so its provider would never delete an old save there"
                ),
                "Make one for saves: anyrig bucket make <name> --for saves",
            ));
        }
        let date = kept.delete_on;
        if until.is_some_and(|until| date < until) {
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "Bucket {name} is deleted with all saves at {date}, and the job can run longer than that"
                ),
                format!("Move its date first: anyrig bucket keep {name} --for <days>"),
            ));
        }
        let id = self.usable_bucket(bucket).await?;
        self.each_file(&id, SAVES, |_| false).await?;
        match self.rule_for_saves(&id, bucket, date).await? {
            // It was asked for a moment ago, and the next look sees it.
            Some(why) if why.cause != Cause::CannotTell => Err(why),
            _ => Ok(()),
        }
    }

    /// Counts what this job can still add to the bucket. It refuses when a cap has no room for that. Without a job it
    /// only says whether there is room.
    pub fn expect_saves(
        &self,
        bucket: &RecordId,
        job: Option<&RecordId>,
        adds: u64,
    ) -> Result<(), Refusal> {
        let at = self.clock.now();
        self.store.write(|write| {
            // Read before that line, or the caps would count it twice.
            let records = write.list(false)?;
            let had = match job {
                Some(job) => write.put_saves_coming(bucket, job, Some(adds))?,
                None => 0,
            };
            let its = records.sound.iter().find(|one| one.id == *bucket);
            let mut record = its.cloned().ok_or_else(|| crate::not_kept(bucket))?;
            ready_bucket(&record)?;
            let after = kept_mut(&mut record)?;
            let before = after.clone();
            after.coming = after.coming.saturating_sub(had).saturating_add(adds);
            let bytes = after.counts_as();
            self.room_for_more(&records, &before, &record, Usd::ZERO)?;
            if job.is_some() {
                write.put_size(bucket, Size { at, bytes })?;
            }
            Ok(())
        })
    }

    /// Nothing of this job comes any more, so the bucket counts as what is in it.
    pub async fn no_more_saves(&self, bucket: &Record, job: &RecordId) -> Result<(), Refusal> {
        let asked_at = self.clock.now();
        let id = ready_bucket(bucket)?;
        let found = self.weigh(&id).await.ok();
        self.store.write(|write| {
            let adds = write.put_saves_coming(&bucket.id, job, None)?;
            self.has_come(write, &bucket.id, adds, (asked_at, found))
        })
    }

    /// Signed addresses for objects of this job, in their order. Each opens one object until that time, or for less
    /// time where the provider wants it so.
    pub async fn addresses(
        &self,
        bucket: &Record,
        job: &RecordId,
        wanted: &[Wanted],
        until: Timestamp,
    ) -> Result<Vec<Link>, Refusal> {
        let (id, place) = (self.usable_bucket(bucket).await?, place_of(job));
        let mut links = Vec::with_capacity(wanted.len());
        for one in wanted {
            let key = format!("{place}{}", one.name);
            links.push(self.buckets()?.link(&id, &key, one.way, until).await?);
        }
        Ok(links)
    }

    /// Everything of this job in the bucket, each by its name below the place of the job.
    pub async fn saves_of(&self, bucket: &Record, job: &RecordId) -> Result<Vec<Object>, Refusal> {
        let (id, place) = (self.usable_bucket(bucket).await?, place_of(job));
        let mut found = Vec::new();
        self.each_file(&id, &place, |mut object| {
            if let Some(name) = object.key.strip_prefix(&place) {
                object.key = name.to_owned();
                found.push(object);
            }
            true
        })
        .await?;
        Ok(found)
    }

    /// One of these objects as text, by way of the new file `file`. Only for a small one.
    pub async fn read_save(
        &self,
        bucket: &Record,
        job: &RecordId,
        object: &Object,
        file: &Path,
    ) -> Result<String, Refusal> {
        let wanted = Wanted {
            way: Way::Get,
            name: object.key.clone(),
        };
        let until = self.clock.now() + OPEN;
        let links = self.addresses(bucket, job, &[wanted], until).await?;
        let get = links.into_iter().map(|link| Errand::Get {
            file: file.to_owned(),
            bytes: object.bytes,
            link,
        });
        let got = Carrier::Here.run(&get.collect::<Vec<_>>()).await;
        let text = got
            .and_then(|_| fs::read_to_string(file).map_err(|e| files::refusal(file, "read", &e)));
        let _ = fs::remove_file(file);
        text
    }

    /// Deletes what this job has saved, but not what lies below `but`. The provider has to show that it is gone.
    pub async fn delete_saves(
        &self,
        bucket: &Record,
        job: &RecordId,
        but: Option<&str>,
    ) -> Result<(), Refusal> {
        let (id, place) = (self.usable_bucket(bucket).await?, place_of(job));
        // What came between two looks is found by the next one, and the last look finds none.
        for _ in 0..LOOKS {
            let mut all = self.saves_of(bucket, job).await?;
            all.retain(|one| but.is_none_or(|but| !one.key.starts_with(but)));
            if all.is_empty() {
                return Ok(());
            }
            steps::reached("keep.saves-seen");
            let keys: Vec<_> = all
                .iter()
                .map(|one| format!("{place}{}", one.key))
                .collect();
            self.delete_all(&id, keys.iter().map(String::as_str))
                .await?;
        }
        Err(Refusal::new(
            Cause::CannotTell,
            format!(
                "The provider says that it deletes the saves of job {job} in bucket {}, and they are still there",
                clean(&bucket.name)
            ),
            "Nothing needs to be done. It is tried again, and what is left goes with the bucket at its date",
        ))
    }
}

/// How often the saves of a job are looked for while they are deleted.
const LOOKS: usize = 3;
