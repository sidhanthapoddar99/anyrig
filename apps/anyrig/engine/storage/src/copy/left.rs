//! How a copy ends, also one whose program was killed: its pieces are dropped, because they bill and no list shows
//! them, and the bucket counts as what is in it again.

use anyrig_base::{files, lock::Lock, steps};
use anyrig_store::{BucketCopy, Change, Pieces};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::DAY,
};
use jiff::Timestamp;

use crate::{Keeping, fresh, kept_of, seen::Seen};

/// Pieces that a provider does not drop when it is asked are gone by themselves after so many days.
const BY_THEMSELVES: i32 = 7;

impl Keeping<'_> {
    /// Has the provider drop these pieces, and forgets them once it has.
    pub(crate) async fn drop_pieces(&self, bucket: &str, pieces: &Pieces) -> Result<(), Refusal> {
        let buckets = self.buckets()?;
        buckets.drop_pieces(bucket, &pieces.key, &pieces.id).await?;
        steps::reached("keep.pieces-dropped");
        self.store.write(|write| write.forget_pieces(pieces))
    }

    /// Drops what this copy has left at the provider. The refusal is `Unsupported` while only time takes it away.
    pub(super) async fn drop_left(&self, bucket: &str, copy: &BucketCopy) -> Result<(), Refusal> {
        let all = self.store.pieces_in(&copy.bucket)?;
        for pieces in all.iter().filter(|one| one.copy == copy.id) {
            let Err(why) = self.drop_pieces(bucket, pieces).await else {
                continue;
            };
            let fix = if why.cause == Cause::Unsupported {
                let age = self.clock.now().duration_since(copy.started_at);
                if age >= DAY * BY_THEMSELVES {
                    self.store.write(|write| write.forget_pieces(pieces))?;
                    continue;
                }
                format!("The provider drops them by itself within {BY_THEMSELVES} days")
            } else {
                "anyrig tries it again on its next run".to_owned()
            };
            return Err(Refusal::new(
                why.cause,
                format!(
                    "The pieces of {} that had come are not dropped yet, and they cost money until then: {}",
                    pieces.key, why.message
                ),
                fix,
            ));
        }
        Ok(())
    }

    /// Closes a copy that has left nothing behind. In the same change the bucket goes from what could come to what
    /// is in it, so at no moment does it count as less than it holds.
    pub(super) async fn close_copy(
        &self,
        mut copy: BucketCopy,
        bucket: &str,
    ) -> Result<(), Refusal> {
        let asked_at = self.clock.now();
        let found = if copy.adds > 0 {
            self.weigh(bucket).await.ok()
        } else {
            None
        };
        copy.ended_at = Some(self.clock.now());
        self.store.write(|write| {
            write.put_copy(&copy)?;
            if copy.adds == 0 {
                return Ok(());
            }
            self.has_come(write, &copy.bucket, copy.adds, (asked_at, found))
        })
    }

    /// Takes over how large a bucket is, once nothing of what could come can come any more. Where nobody could count to
    /// the end, all that could be added counts as there.
    pub(crate) fn has_come(
        &self,
        write: &Change<'_>,
        bucket: &RecordId,
        adds: u64,
        (asked_at, found): (Timestamp, Option<Seen>),
    ) -> Result<(), Refusal> {
        let mut record = fresh(write, bucket)?;
        let most = kept_of(&record)?.known_bytes().saturating_add(adds);
        let seen = match found {
            Some(seen) if !seen.at_least => seen,
            found => Seen {
                asked_at,
                bytes: found.map_or(most, |seen| seen.bytes.max(most)),
                at_least: true,
            },
        };
        self.put_seen(write, &mut record, seen)
    }

    /// Ends the copies of this bucket whose programs were killed, or that could not clean up after themselves.
    pub(crate) async fn settle_copies(&self, id: &RecordId, bucket: &str) -> Result<(), Refusal> {
        for copy in self.open_copies(id)? {
            let path = self.home.lock(copy.id.as_str());
            // Whoever makes a copy holds its lock until the copy is closed.
            let Some(_lock) = Lock::try_take(&path)? else {
                continue;
            };
            // The program that held it may just have closed it.
            if self.open_copies(id)?.iter().any(|one| one.id == copy.id) {
                match self.drop_left(bucket, &copy).await {
                    // It stays open, and so it counts, until time has taken its pieces away.
                    Err(why) if why.cause == Cause::Unsupported => continue,
                    answer => answer?,
                }
                self.close_copy(copy, bucket).await?;
            }
            files::remove(&path)?;
        }
        Ok(())
    }

    fn open_copies(&self, bucket: &RecordId) -> Result<Vec<BucketCopy>, Refusal> {
        let mut all = self.store.bucket_copies(bucket)?;
        all.retain(|copy| copy.ended_at.is_none());
        Ok(all)
    }
}
