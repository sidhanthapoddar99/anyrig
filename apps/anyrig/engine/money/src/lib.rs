//! What the providers say it cost, what credit is left, what costs money beside the servers, and reports
//! from the records.
//!
//! Nothing here starts, extends or ends a server, and no cap is counted from it: a bill is late, and a credit
//! makes nothing cheaper. A provider is asked only by [`fetch`], which its caller runs when somebody asked for
//! it. Everything else works from what is kept.

mod compare;
mod credits;
mod export;
mod fresh;
mod grants;
mod keep;
mod month;
mod report;
mod still;
mod view;
mod warn;

pub mod fetch;

use anyrig_config::Config;
use anyrig_store::Store;
use jiff::{Timestamp, tz::TimeZone};

pub use compare::{Account, Bills, Comparison, Gap, NOT_TOLD, Name, State, ThingBill};
pub use credits::{
    AccountCredits, CreditChanged, CreditState, CreditView, Credits, NewCredit, Source, add_credit,
    remove_credit,
};
pub use export::{Format, Rows, export, write_file};
pub use month::Month;
pub use report::{Ask, By, HoursSeen, Idle, Report, ReportRow, Sort, UnitsUsed, Waiting};
pub use still::{Looked, NotSeen, StillBilling, Thing, still_billing};
pub use view::{Net, Shown};
pub use warn::notices;

/// What every answer here works from.
#[derive(Clone, Copy)]
pub struct Desk<'a> {
    pub store: &'a Store,
    pub config: &'a Config,
    pub now: Timestamp,
    /// The zone of this computer. A bill goes by the zone of its provider instead.
    pub zone: &'a TimeZone,
    /// The provider's own IDs of what this computer started and the database knows nothing about.
    pub lost: &'a [String],
}
