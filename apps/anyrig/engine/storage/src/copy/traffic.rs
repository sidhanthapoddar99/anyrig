//! What the bytes of a copy cost on their way. A provider charges for what leaves its network and not for what comes in.

use anyrig_store::{BucketCopy, Records, Sent};
use anyrig_types::{cause::Refusal, kept::GIB, money::Usd};

use crate::{Keeping, not_kept};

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
    /// Rounded up. One that is too large to count is more than any cap.
    pub(super) fn costs(self, bytes: u64) -> Usd {
        let Self::At(each) = self else {
            return Usd::ZERO;
        };
        let all = (u128::from(each.micros()) * u128::from(bytes)).div_ceil(u128::from(GIB));
        Usd::from_micros(u64::try_from(all).unwrap_or(u64::MAX))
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

fn add(one: Usd, other: Usd) -> Usd {
    one.checked_add(other).unwrap_or(Usd::from_micros(u64::MAX))
}

#[cfg(test)]
mod tests {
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
