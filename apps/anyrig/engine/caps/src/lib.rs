//! What the servers cost, and how much of each cap is taken. The screens show these sums and a start is
//! refused by them, so a screen never shows room that a start does not find.
//!
//! It reads no file and changes nothing. Whoever spends money opens a [`Book`] inside the change of the
//! database that sets the money aside. Another start waits until that change is done, so two of them never
//! see the same room.

mod book;
mod cost;
mod doubt;
mod hidden;
mod kept;
mod shared;
mod smallest;
mod taken;
mod units;

use anyrig_types::{cause::Refusal, money::Usd};
use jiff::{Timestamp, tz::TimeZone};

pub use book::{Book, Money};
pub use cost::{Cost, cost_of, cost_so_far, cost_with};
pub use hidden::{Hidden, Stated};
pub use kept::{Ahead, KeptMoney, ListPrice, Running, ahead_of, cost_of_keeping, per_month};
pub use shared::{Sum, with_keys};
pub use taken::{Room, Span, Taken, covered};
pub use units::{UnitsTaken, most_units};

/// The start of this month in `zone`. Bills and credits run by the month, so a cap does too.
pub fn month_start(now: Timestamp, zone: &TimeZone) -> Result<Timestamp, Refusal> {
    now.to_zoned_datetime(zone.clone())
        .first_of_month()
        .and_then(|day| day.start_of_day())
        .map(|day| day.timestamp())
        .map_err(|e| Refusal::internal(format!("A month could not be counted: {e}")))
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
