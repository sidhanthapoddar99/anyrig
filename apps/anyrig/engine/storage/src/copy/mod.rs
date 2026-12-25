//! Copies between a bucket and a server or this computer.
//!
//! - The other side never gets a login, only addresses that open one file each and end soon.
//! - What may hold secrets is never copied, in no direction.
//! - A file that is there already with the same content is not sent again. Another one is only replaced when the
//!   person said so.
//! - What a copy adds counts against the caps before its first file is sent, and until the copy has ended.
//! - Its lock is held from before it is written down until it is closed, so a free one means a killed program.

mod fetch;
mod left;
mod links;
mod send;
mod traffic;

use std::{
    future::Future,
    path::{Path, PathBuf},
};

use anyrig_access::Carrier;
use anyrig_base::{files, lock::Lock, random, stop::Asked};
use anyrig_store::{BucketCopy, Sent};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{SAVES, Size, UseFor},
    money::Usd,
    record::Record,
    words::clean,
};

use crate::{Keeping, kept_mut, kept_of, size::ready_bucket};

pub(crate) use links::OPEN;
pub use traffic::{Leaves, Traffic};

/// Tells how many files and bytes are done.
pub type Tell<'a> = &'a (dyn Fn(u64, u64) + Sync);

/// One copy that somebody asks for.
pub struct Copying<'a> {
    /// The bucket's record.
    pub bucket: &'a Record,
    /// The place in the bucket, without a slash at either end. Empty for all of it.
    pub prefix: String,
    pub carrier: Carrier<'a>,
    /// The server on the other side. Nothing for this computer.
    pub server: Option<RecordId>,
    /// The file or folder there.
    pub path: PathBuf,
    /// Whether files that are there already with other content are replaced.
    pub replace: bool,
    /// What the bytes cost on their way.
    pub traffic: Traffic,
    pub asked: &'a Asked,
    pub tell: Tell<'a>,
}

/// What a copy did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    pub id: RecordId,
    pub files: u64,
    pub bytes: u64,
    /// The files that were there already with the same content.
    pub same: u64,
    /// The files that may hold secrets, so they stayed where they are.
    pub left_out: Vec<String>,
    /// What the traffic cost. Nothing when nobody knows the price of a part of it, and then no cap counts that part.
    pub traffic: Option<Usd>,
}

/// What came out of the work itself, before it is written down.
struct Done {
    files: u64,
    bytes: u64,
    same: u64,
    left_out: Vec<String>,
    sent: Sent,
    /// Whether nobody knows what a part of the traffic cost.
    hides: bool,
}

impl Copying<'_> {
    /// The key of a file by its path below the folder. A key is text, so another name cannot go into a bucket.
    fn key(&self, below: &Path) -> Result<String, Refusal> {
        let name = below.to_str().ok_or_else(|| {
            Refusal::new(
                Cause::Usage,
                format!("{} has a name that is no text", below.display()),
                "Give it another name. A bucket takes only text",
            )
        })?;
        Ok(if self.prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{}/{name}", self.prefix)
        })
    }

    /// Refuses a name below which the provider deletes by age, because that rule is for anyrig's own saves.
    fn is_beside_the_saves(&self, key: &str) -> Result<(), Refusal> {
        let is_for_saves = kept_of(self.bucket)?.use_for == Some(UseFor::Saves);
        if !is_for_saves || !key.starts_with(SAVES) {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Usage,
            format!(
                "{SAVES} in bucket {} is for what anyrig saves by itself, and the provider deletes it by its age",
                clean(&self.bucket.name)
            ),
            "Name another place in the bucket",
        ))
    }

    /// Works until somebody asks to stop. Only for work that leaves nothing behind when it is cut off.
    async fn unless_stopped<T>(
        &self,
        left: &str,
        work: impl Future<Output = Result<T, Refusal>>,
    ) -> Result<T, Refusal> {
        tokio::select! {
            done = work => done,
            () = self.asked.reaches(1) => Err(stopped(left)),
        }
    }

    /// The place in the bucket, for a person.
    fn place(&self) -> String {
        if self.prefix.is_empty() {
            format!("{}:", self.bucket.name)
        } else {
            format!("{}:{}", self.bucket.name, self.prefix)
        }
    }
}

fn stopped(what: &str) -> Refusal {
    Refusal::new(
        Cause::Stopped,
        format!("It was told to stop. {what}"),
        "Ask for it again. What is whole there already is not sent twice",
    )
}

impl Keeping<'_> {
    /// Copies files into the bucket.
    pub async fn send(&self, copying: &Copying<'_>) -> Result<Copied, Refusal> {
        let bucket = self.usable_bucket(copying.bucket).await?;
        let ends = (copying.path.to_string_lossy().into_owned(), copying.place());
        // What a killed copy left bills on. Whatever cannot be settled now goes on counting.
        let _ = self.settle_copies(&copying.bucket.id, &bucket).await;
        let (_lock, mut copy) = self.begin(copying, ends)?;
        let done = self.send_all(copying, &bucket, &mut copy).await;
        self.end(copy, &bucket, done).await
    }

    /// Copies files out of the bucket, to a place where nothing is yet.
    pub async fn fetch(&self, copying: &Copying<'_>) -> Result<Copied, Refusal> {
        let bucket = self.usable_bucket(copying.bucket).await?;
        let ends = (copying.place(), copying.path.to_string_lossy().into_owned());
        let (_lock, mut copy) = self.begin(copying, ends)?;
        let done = self.fetch_all(copying, &bucket, &mut copy).await;
        self.end(copy, &bucket, done).await
    }

    fn begin(
        &self,
        copying: &Copying<'_>,
        (from, to): (String, String),
    ) -> Result<(Lock, BucketCopy), Refusal> {
        let now = self.clock.now();
        let copy = BucketCopy {
            id: random::record_id(now)?,
            bucket: copying.bucket.id.clone(),
            server: copying.server.clone(),
            from,
            to,
            files: None,
            bytes: None,
            adds: 0,
            sent: Sent::default(),
            is_whole: None,
            started_at: now,
            ended_at: None,
        };
        let lock = Lock::take_or_refuse(&self.home.lock(copy.id.as_str()), "making this copy")?;
        self.store.write(|write| write.put_copy(&copy))?;
        Ok((lock, copy))
    }

    /// Writes down how a copy ended, whatever came of it, because a part of the files may be there. One whose pieces
    /// are not dropped yet stays open, and so it counts, until a later run has dropped them.
    async fn end(
        &self,
        mut copy: BucketCopy,
        bucket: &str,
        done: Result<Done, Refusal>,
    ) -> Result<Copied, Refusal> {
        if let Err(left) = self.drop_left(bucket, &copy).await {
            let Err(why) = done else {
                return Err(left);
            };
            let message = format!("{}. {}", why.message.trim_end_matches('.'), left.message);
            return Err(Refusal::new(why.cause, message, left.fix));
        }
        copy.is_whole = Some(done.is_ok());
        if let Ok(done) = &done {
            copy.files = Some(done.files);
            copy.bytes = Some(done.bytes);
            // One that broke off keeps what was set aside, because nobody sees how much of it was on its way.
            copy.sent = done.sent;
        }
        let id = copy.id.clone();
        self.close_copy(copy, bucket).await?;
        files::remove(&self.home.lock(id.as_str()))?;
        let done = done?;
        Ok(Copied {
            id,
            files: done.files,
            bytes: done.bytes,
            same: done.same,
            left_out: done.left_out,
            traffic: match done.hides {
                true => None,
                false => done.sent.bucket.checked_add(done.sent.server),
            },
        })
    }

    /// Counts what the copy can add to the bucket and what its traffic costs at most, before any of it is sent. The caps
    /// are asked in the same change that writes it down, and beside what other copies can still add.
    fn set_aside(&self, copy: &mut BucketCopy, adds: u64, sent: Sent) -> Result<(), Refusal> {
        let counted = BucketCopy {
            adds,
            sent,
            ..copy.clone()
        };
        let at = self.clock.now();
        self.store.write(|write| {
            let records = write.list(false)?;
            let its = records.sound.iter().find(|one| one.id == copy.bucket);
            let mut record = its.cloned().ok_or_else(|| crate::not_kept(&copy.bucket))?;
            // Somebody may have begun to delete it since it was looked at.
            ready_bucket(&record)?;
            let before = kept_of(&record)?.clone();
            let after = kept_mut(&mut record)?;
            after.coming = after.coming.saturating_add(adds);
            let bytes = after.counts_as();
            self.room_for_more(&records, &before, &record, sent.bucket)?;
            self.room_for_sending(&records, copy, sent)?;
            write.put_copy(&counted)?;
            if adds == 0 {
                return Ok(());
            }
            write.put_size(&copy.bucket, Size { at, bytes })
        })?;
        *copy = counted;
        Ok(())
    }
}
