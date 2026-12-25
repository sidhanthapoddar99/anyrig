//! Where the time and the money went, from anyrig's own records. It asks no provider, so it says the same with
//! and without a network, and every sum comes from the same place as those of the caps.
//!
//! It holds every record of this home, also of what another computer asked for, because its total is then the
//! one of the cost page.

mod group;
mod idle;
mod single;
mod waiting;

use anyrig_caps::Book;
use anyrig_store::Starters;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    units::number,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{Desk, Net};

pub use idle::{HoursSeen, Idle};
pub(crate) use single::{
    Cell, IDLE, Lines, WAITING, cost, days, idle as idle_cells, kept, money, runs, servers, text,
    waiting as waiting_cells,
};
pub use waiting::Waiting;

/// What a row stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum By {
    Day,
    Month,
    Project,
    Account,
    Provider,
    Type,
    Region,
    /// The computer that asked for it.
    Asker,
    Server,
    /// The value of this label.
    Label(String),
}

impl By {
    /// The words that people type, without the label.
    pub const WORDS: [&str; 9] = [
        "day", "month", "project", "account", "provider", "type", "region", "asker", "server",
    ];

    pub fn word(&self) -> String {
        let at = match self {
            Self::Day => 0,
            Self::Month => 1,
            Self::Project => 2,
            Self::Account => 3,
            Self::Provider => 4,
            Self::Type => 5,
            Self::Region => 6,
            Self::Asker => 7,
            Self::Server => 8,
            Self::Label(name) => return format!("label:{name}"),
        };
        Self::WORDS[at].to_owned()
    }

    const fn is_time(&self) -> bool {
        matches!(self, Self::Day | Self::Month)
    }
}

impl std::str::FromStr for By {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        if let Some(name) = text.strip_prefix("label:").filter(|name| !name.is_empty()) {
            return Ok(Self::Label(name.to_owned()));
        }
        Ok(match text {
            "day" => Self::Day,
            "month" => Self::Month,
            "project" => Self::Project,
            "account" => Self::Account,
            "provider" => Self::Provider,
            "type" => Self::Type,
            "region" => Self::Region,
            "asker" => Self::Asker,
            "server" => Self::Server,
            _ => {
                return Err(format!(
                    "use one of: {}, label:<name>",
                    Self::WORDS.join(", ")
                ));
            }
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// The most expensive first, and before them those whose cost cannot be told, because one of them may run away.
    /// Days and months stay in their order.
    #[default]
    Cost,
    Hours,
    /// The one that did nothing for longest first, and last those of which nobody knows it.
    Idle,
    /// The same by what that cost.
    IdleCost,
    Name,
}

impl Sort {
    /// The words that people type.
    pub const WORDS: [&str; 5] = ["cost", "hours", "idle", "idle-cost", "name"];
}

impl std::str::FromStr for Sort {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        Ok(match text {
            "cost" => Self::Cost,
            "hours" => Self::Hours,
            "idle" => Self::Idle,
            "idle-cost" => Self::IdleCost,
            "name" => Self::Name,
            _ => return Err(format!("use one of: {}", Self::WORDS.join(", "))),
        })
    }
}

/// What a report knows of the servers beside their costs.
#[derive(Clone, Copy)]
pub(crate) struct Known<'a> {
    /// What somebody saw of them.
    pub(crate) hours: &'a HoursSeen,
    /// What each was started for.
    pub(crate) starters: &'a Starters,
}

/// What a report is about.
#[derive(Clone, Debug)]
pub struct Ask {
    pub from: Timestamp,
    /// The first moment that is not in it any more.
    pub to: Timestamp,
    pub by: By,
    pub sort: Sort,
    /// Only so many rows. The total still holds all of them.
    pub top: Option<usize>,
    pub project: Option<String>,
    /// The account's name in the config.
    pub account: Option<String>,
}

impl Ask {
    /// Where the same length of time right before it begins. A time that goes on is only as long as it has been so
    /// far, or half a month would be held against a whole one.
    pub(crate) fn before(&self, now: Timestamp) -> Timestamp {
        let so_far = self.to.min(now).max(self.from);
        self.from
            .checked_add(self.from.duration_since(so_far))
            .unwrap_or(Timestamp::MIN)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Report {
    #[schemars(with = "String")]
    pub from: Timestamp,
    #[schemars(with = "String")]
    pub to: Timestamp,
    /// The time zone in which its days and months begin.
    pub zone: String,
    /// What a row stands for, such as `project` or `label:team`.
    pub by: String,
    pub rows: Vec<ReportRow>,
    /// All rows together, also those that `top` left out.
    pub total: ReportRow,
    /// True when the cost of something cannot be told, or when a record cannot be read. The sums are then the least it
    /// can be.
    pub at_least: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ReportRow {
    pub name: String,
    /// The server that the row is about, when there is one row for each.
    pub server: Option<RecordId>,
    /// The bucket, the snapshot or the image that it is about, in the same kind of report.
    pub kept_id: Option<RecordId>,
    pub servers: usize,
    /// How many buckets, snapshots and images were there in that time.
    pub kept: usize,
    /// How long the servers ran.
    pub seconds: u64,
    /// The part of that time in which its servers did nothing. Nothing when nobody knows it, which is not the same as
    /// 0.
    pub idle: Option<Idle>,
    /// The part in which its servers waited in a pool. That is not idle, and it costs all the same. Nothing when none
    /// did.
    pub waiting: Option<Waiting>,
    pub cost: Usd,
    /// The part of `cost` for what is kept.
    pub kept_cost: Usd,
    /// True when the cost of something in this row cannot be told, so `cost` is only the least it can be.
    pub at_least: bool,
    /// What all of it cost in the same length of time right before. Nothing for a day or a month, whose row above
    /// says it, and nothing when it cannot be told.
    pub before: Option<Usd>,
    /// What was used of units that are no dollars. The dollars of them are in `cost`, at the rate of the start.
    pub units: Vec<UnitsUsed>,
    /// What the provider bills for this account and this month. Only for whole months by account, and only when
    /// somebody has asked for the bill before.
    pub billed: Option<Net>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct UnitsUsed {
    /// Such as `compute units`.
    pub unit: String,
    /// Such as `12.5`. Nothing when none of it can be told, which is not the same as 0.
    pub amount: Option<String>,
    /// True when it cannot be told for some server, so it is only the least it can be.
    pub at_least: bool,
    /// Such as `12.5 compute units`.
    pub text: String,
    #[serde(skip)]
    pub(crate) thousandths: u64,
}

impl UnitsUsed {
    pub(crate) fn of(unit: &str, thousandths: u64, at_least: bool) -> Self {
        let is_known = thousandths > 0 || !at_least;
        let text = match (is_known, at_least) {
            (false, _) => format!("{unit}: not known"),
            (true, true) => format!("at least {} {unit}", number(thousandths)),
            (true, false) => format!("{} {unit}", number(thousandths)),
        };
        Self {
            unit: unit.to_owned(),
            amount: is_known.then(|| number(thousandths).replace(',', "")),
            at_least,
            text,
            thousandths,
        }
    }
}

impl Report {
    /// `seen` is what somebody saw of the servers, from the beginning of the report on.
    pub fn make(
        desk: Desk<'_>,
        book: &Book<'_>,
        ask: &Ask,
        seen: &HoursSeen,
    ) -> Result<Self, Refusal> {
        if ask.from >= ask.to {
            return Err(Refusal::new(
                Cause::Usage,
                "The report ends before it begins",
                "Give an earlier start or a later end",
            ));
        }
        let starters = desk.store.starters()?;
        let known = Known {
            hours: seen,
            starters: &starters,
        };
        let picked = group::Picked::of(book, ask, known);
        let mut rows = if ask.by.is_time() {
            picked.by_time(desk, ask)?
        } else {
            picked.by_name(desk, ask)?
        };
        match ask.sort {
            Sort::Cost if ask.by.is_time() => {}
            Sort::Cost => {
                rows.sort_by(|a, b| {
                    (b.at_least, b.cost)
                        .cmp(&(a.at_least, a.cost))
                        .then_with(|| a.name.cmp(&b.name))
                });
            }
            Sort::Hours => {
                rows.sort_by(|a, b| b.seconds.cmp(&a.seconds).then_with(|| a.name.cmp(&b.name)));
            }
            Sort::Idle => {
                let time = |row: &ReportRow| row.idle.as_ref().map(|its| its.seconds);
                rows.sort_by(|a, b| time(b).cmp(&time(a)).then_with(|| a.name.cmp(&b.name)));
            }
            Sort::IdleCost => {
                let worth = |row: &ReportRow| row.idle.as_ref().map(|its| its.worth);
                rows.sort_by(|a, b| worth(b).cmp(&worth(a)).then_with(|| a.name.cmp(&b.name)));
            }
            Sort::Name => rows.sort_by(|a, b| a.name.cmp(&b.name)),
        }
        rows.truncate(ask.top.unwrap_or(usize::MAX));
        let total = picked.row(
            "All together".to_owned(),
            (ask.from, ask.to),
            Some(ask.before(desk.now)),
            desk.now,
        )?;
        Ok(Self {
            from: ask.from,
            to: ask.to,
            zone: desk
                .zone
                .iana_name()
                .unwrap_or("this computer's time")
                .to_owned(),
            by: ask.by.word(),
            rows,
            at_least: total.at_least,
            total,
        })
    }
}
