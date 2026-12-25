//! What the bytes of a copy cost on their way. A provider charges for what leaves its network and not for what comes in.

use anyrig_base::random;
use anyrig_store::{BucketCopy, Records, Sent};
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, server::SavesCost};

use crate::{Keeping, kept_of, not_kept};

/// What a GiB costs that leaves one side of a copy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Leaves {
    /// It stays in one region of one provider, or it leaves a computer of the person's own.
    #[default]
    Free,
    At(Usd),
    /// Nobody says what it costs, so no cap counts it.
    NotKnown,
}

/// The price of both sides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traffic {
    pub from_bucket: Leaves,
    pub from_server: Leaves,
}

impl Leaves {
    /// Rounded up, and nothing where nobody knows the price.
    pub fn costs(self, bytes: u64) -> Usd {
        match self {
            Self::At(each) => each.per_gib_for(bytes),
            Self::Free | Self::NotKnown => Usd::ZERO,
        }
    }

    /// Whether something left here at a price that nobody knows.
    pub(super) fn hides(self, bytes: u64) -> bool {
        self == Self::NotKnown && bytes > 0
    }
}

impl Keeping<'_> {
    /// Refuses a copy whose traffic does not fit under the caps of the server that sends it. What was announced with
    /// the server's start has its money already, so only what goes beyond that is new.
    pub(super) fn room_for_sending(
        &self,
        records: &Records,
        copy: &BucketCopy,
        sent: Sent,
    ) -> Result<(), Refusal> {
        let Some(server) = copy.server.as_ref().filter(|_| sent.server > Usd::ZERO) else {
            return Ok(());
        };
        let record = records.sound.iter().find(|one| one.id == *server);
        let record = record.ok_or_else(|| not_kept(server))?;
        let its = record.server().ok_or_else(|| not_kept(server))?;
        let mut after = its.beside;
        after.copied = add(after.copied, sent.server);
        let more = after.copied_beyond().less(its.beside.copied_beyond());
        // What it reads back leaves the bucket in the same moment, and one cap can cover both.
        let more = add(more, sent.bucket);
        self.with_book(records, |book| book.check(record, more).map(drop))
    }
}

impl Keeping<'_> {
    /// Counts what the saves of this job cost on their way out of the server, in place of what stood there. Only what is
    /// new in the most of it needs room under the caps of the server.
    pub fn count_saves(
        &self,
        server: &RecordId,
        job: &RecordId,
        costs: SavesCost,
    ) -> Result<(), Refusal> {
        self.store.write(|write| {
            let records = write.list(false)?;
            let had = write.put_saves_sent(server, job, costs)?;
            let more = costs.most.less(had);
            if more == Usd::ZERO {
                return Ok(());
            }
            let record = records.sound.iter().find(|one| one.id == *server);
            let record = record.ok_or_else(|| not_kept(server))?;
            self.with_book(&records, |book| book.check(record, more).map(drop))
        })
    }

    /// Counts what a server reads back from the saves of a job, which leaves the bucket. Refuses when a cap of the
    /// bucket has no room for that. Without a server it only says whether there is room. A server reads them once, so a
    /// program that takes this up after another one was killed counts nothing again.
    pub fn count_reading(
        &self,
        bucket: &RecordId,
        server: Option<&RecordId>,
        (from, bytes): (String, u64),
        costs: Usd,
    ) -> Result<(), Refusal> {
        if costs == Usd::ZERO {
            return Ok(());
        }
        if let Some(server) = server {
            let copies = self.store.server_copies(Some(server))?;
            let mut copies = copies.iter();
            if copies.any(|one| one.bucket == *bucket && one.from == from) {
                return Ok(());
            }
        }
        let now = self.clock.now();
        self.store.write(|write| {
            let records = write.list(false)?;
            let record = records.sound.iter().find(|one| one.id == *bucket);
            let record = record.ok_or_else(|| not_kept(bucket))?;
            self.room_for_more(&records, kept_of(record)?, record, costs)?;
            let Some(server) = server else {
                return Ok(());
            };
            write.put_copy(&BucketCopy {
                id: random::record_id(now)?,
                bucket: bucket.clone(),
                server: Some(server.clone()),
                from,
                to: server.to_string(),
                files: None,
                bytes: Some(bytes),
                adds: 0,
                sent: Sent {
                    bucket: costs,
                    server: Usd::ZERO,
                },
                is_whole: None,
                started_at: now,
                ended_at: Some(now),
            })
        })
    }
}

fn add(one: Usd, other: Usd) -> Usd {
    one.checked_add(other).unwrap_or(Usd::from_micros(u64::MAX))
}

#[cfg(test)]
mod tests {
    use anyrig_types::kept::GIB;

    use super::*;

    #[test]
    fn a_part_of_a_gib_costs_its_part_and_never_nothing() {
        let each = Leaves::At(Usd::from_micros(90_000));
        assert_eq!(each.costs(10 * GIB), Usd::from_micros(900_000));
        assert_eq!(each.costs(GIB / 2), Usd::from_micros(45_000));
        assert_eq!(each.costs(1), Usd::from_micros(1));
        assert_eq!(each.costs(0), Usd::ZERO);
        let most = Leaves::At(Usd::from_micros(u64::MAX)).costs(u64::MAX);
        assert_eq!(most, Usd::from_micros(u64::MAX));
        assert!(Leaves::NotKnown.hides(1) && !Leaves::NotKnown.hides(0));
        assert!(!each.hides(1) && !Leaves::Free.hides(1));
    }
}
