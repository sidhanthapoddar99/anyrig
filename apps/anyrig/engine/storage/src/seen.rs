//! The size of a thing as somebody has just seen it, and how it gets into the record.

use anyrig_store::Change;
use anyrig_types::{
    cause::Refusal,
    kept::{DAY, Size, What},
    record::Record,
};
use jiff::Timestamp;

use crate::{Keeping, copy::OPEN, fresh, kept_mut, kept_of, size::MOST_FILES, whole_gib};

/// What a look found.
pub(crate) struct Seen {
    /// When the look began. What came after that may be missing in it.
    pub(crate) asked_at: Timestamp,
    pub(crate) bytes: u64,
    /// True when it was not counted to the end, so there is more.
    pub(crate) at_least: bool,
}

impl Keeping<'_> {
    /// How much lies in a bucket now.
    pub(crate) async fn weigh(&self, bucket: &str) -> Result<Seen, Refusal> {
        let asked_at = self.clock.now();
        let folder = self.look_into(bucket, "", Some(MOST_FILES)).await?;
        Ok(Seen {
            asked_at,
            bytes: folder.bytes,
            at_least: folder.at_least,
        })
    }

    /// Reads its size and writes it down. A size that the provider does not say changes nothing, and never becomes 0.
    pub(crate) async fn read_size(&self, record: &mut Record, id: &str) -> Result<(), Refusal> {
        let kept = kept_of(record)?;
        if kept.what == What::Bucket {
            let seen = self.weigh(id).await?;
            return self.write_size(record, seen);
        }
        let asked_at = self.clock.now();
        let shown = self.look(kept.what, &kept.region, id).await?;
        let Some(bytes) = shown.and_then(|shown| shown.bytes) else {
            return Ok(());
        };
        self.write_size(
            record,
            Seen {
                asked_at,
                bytes,
                at_least: false,
            },
        )
    }

    /// Writes down how large it is, and nothing else of the record.
    pub(crate) fn write_size(&self, record: &mut Record, seen: Seen) -> Result<(), Refusal> {
        *record = self.store.write(|write| {
            let mut now = fresh(write, &record.id)?;
            self.put_seen(write, &mut now, seen)?;
            Ok(now)
        })?;
        Ok(())
    }

    /// The same inside a change that has just read this record.
    pub(crate) fn put_seen(
        &self,
        write: &Change<'_>,
        record: &mut Record,
        seen: Seen,
    ) -> Result<(), Refusal> {
        // It can have been deleted while somebody looked.
        if !record.is_open() {
            return Ok(());
        }
        let at = self.clock.now();
        let kept = kept_mut(record)?;
        // A size that came in while this look was under way can hold files that the look had passed already. Nobody
        // knows which of the two is right, so the larger one counts.
        let overlaps = kept.size.is_some_and(|last| last.at > seen.asked_at);
        let bytes = if seen.at_least || overlaps {
            seen.bytes.max(kept.known_bytes())
        } else {
            seen.bytes
        };
        kept.size = Some(Size { at, bytes });
        // A server never starts from it on a smaller disk, whatever somebody said of its size before. It is never less
        // than before, because some providers say only what is in use of the disk.
        kept.disk_gib = kept.disk_gib.map(|least| least.max(whole_gib(bytes)));
        // What it costs from here on is counted with what is still coming.
        let bytes = kept.counts_as();
        record.changed_at = at;
        write.put(record)?;
        write.put_size(&record.id, Size { at, bytes })
    }

    /// Whether its size has to be read again. That is once a day, and once when the addresses that a server got for
    /// a copy have ended. Until then the server could still send something else than it had said.
    pub(crate) fn is_old(&self, record: &Record) -> Result<bool, Refusal> {
        let now = self.clock.now();
        let kept = kept_of(record)?;
        let Some(size) = kept.size.filter(|size| now.duration_since(size.at) < DAY) else {
            return Ok(true);
        };
        if kept.what != What::Bucket {
            return Ok(false);
        }
        let copies = self.store.bucket_copies(&record.id)?;
        Ok(copies.iter().any(|copy| {
            let closed = copy.ended_at.and_then(|at| at.checked_add(OPEN).ok());
            let sent = copy.server.is_some() && copy.adds > 0;
            sent && closed.is_some_and(|closed| closed <= now && size.at < closed)
        }))
    }
}
