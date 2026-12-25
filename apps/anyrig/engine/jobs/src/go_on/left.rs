//! What is left for one more server of a job, under the most and the longest time that a person set for all of them.

use anyrig_actions::start::How;
use anyrig_caps::{Book, Cost, Money, sum};
use anyrig_lifecycle::SHORTEST;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    server::EndedHow,
};
use jiff::SignedDuration;

use crate::{
    job::{Job, JobState},
    plan::Again,
    ways::Jobs,
};

/// After this many servers in a row that were taken back, `any` stops trying Spot.
const TAKEN: usize = 2;

/// What is left for one more server.
pub(super) enum Left {
    Room(InRoom),
    No(JobState, String),
}

/// The time and the money that one more server can have, and how it may be paid for.
pub(super) struct InRoom {
    pub(super) time: SignedDuration,
    pub(super) max_usd: Usd,
    pub(super) paid: How,
}

impl Jobs<'_> {
    /// The time and the money that the next server can have.
    pub(super) fn what_is_left(&self, job: &Job, again: &Again) -> Result<Left, Refusal> {
        let left = again.until.duration_since(self.now());
        if left < SHORTEST {
            return Ok(Left::No(
                JobState::OutOfTime,
                "its longest time is nearly over, and a server runs for at least an hour"
                    .to_owned(),
            ));
        }
        let spent = self.most_spent(&job.before)?;
        let Some(max_usd) = less(again.max_usd, spent) else {
            return Ok(Left::No(
                JobState::OutOfMoney,
                format!(
                    "its servers can have cost {spent}, and the most for all of them is {}",
                    again.max_usd
                ),
            ));
        };
        let paid = match again.paid {
            How::Any if self.was_taken_back_often(&job.before)? => How::OnDemand,
            paid => paid,
        };
        Ok(Left::Room(InRoom {
            // Whole minutes, so that the same request reads the same after it was written down.
            time: SignedDuration::from_mins(again.time.min(left).as_mins()),
            max_usd,
            paid,
        }))
    }

    /// What the job's servers have cost, by anyrig's own count and at the price of their start.
    pub(crate) fn cost_of(&self, servers: &[RecordId]) -> Result<Usd, Refusal> {
        self.sum_of(servers, |money| money.cost)
    }

    /// The most that they can have cost, which is what counts against the most of the job.
    pub(super) fn most_spent(&self, servers: &[RecordId]) -> Result<Usd, Refusal> {
        self.sum_of(servers, |money| money.counted)
    }

    /// A cost that nobody knows is a refusal, because taking it for nothing would let the job pass its most.
    fn sum_of(
        &self,
        servers: &[RecordId],
        which: fn(&Money<'_>) -> Option<Cost>,
    ) -> Result<Usd, Refusal> {
        let records = self.engine.store.list(false)?;
        let book = Book::open(
            &records,
            &[],
            &self.engine.config,
            self.now(),
            self.engine.zone(),
        )?;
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
