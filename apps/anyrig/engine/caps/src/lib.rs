//! What the servers cost, and how much of each cap is taken. The screens show these sums and a start is
//! refused by them, so a screen never shows room that a start does not find.
//!
//! It reads no file and changes nothing. Whoever spends money opens a [`Book`] inside the change of the
//! database that sets the money aside. Another start waits until that change is done, so two of them never
//! see the same room.

mod book;
mod cost;
mod kept;
mod taken;

use anyrig_store::Damaged;
use anyrig_types::{cause::Refusal, money::Usd};
use jiff::{Timestamp, tz::TimeZone};

pub use book::{Book, Money};
pub use cost::{Cost, cost_of};
pub use kept::{Ahead, KeptMoney, ahead_of, cost_of_keeping, per_month};
pub use taken::{Room, Span, Taken, covered};

/// The start of this month in `zone`. Bills and credits run by the month, so a cap does too.
pub fn month_start(now: Timestamp, zone: &TimeZone) -> Result<Timestamp, Refusal> {
    now.to_zoned_datetime(zone.clone())
        .first_of_month()
        .and_then(|day| day.start_of_day())
        .map(|day| day.timestamp())
        .map_err(|e| Refusal::internal(format!("A month could not be counted: {e}")))
}

/// Whether something of what was spent since `from`, or is set aside, may be missing with this record. A
/// closed one counts as long as its server can have cost something in that time. It may belong to any
/// account, because a row whose body is damaged proves nothing else about itself.
pub fn may_count(one: &Damaged, from: Timestamp) -> bool {
    one.may_hold_a_cost() && (one.open || one.changed_at >= from)
}

/// Adds up. A sum that does not fit is an error, because a smaller one would slip under a cap.
pub fn sum(amounts: impl Iterator<Item = Usd>) -> Result<Usd, Refusal> {
    let mut all = Usd::ZERO;
    for amount in amounts {
        all = all.checked_add(amount).ok_or_else(too_large)?;
    }
    Ok(all)
}

fn too_large() -> Refusal {
    Refusal::internal("A cost is too large to count")
}

#[cfg(test)]
mod tests;
