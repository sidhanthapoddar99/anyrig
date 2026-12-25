//! A calendar month, which is what a provider bills by.

use std::{fmt, str::FromStr};

use anyrig_types::cause::Refusal;
use jiff::{Timestamp, ToSpan, civil::Date, tz::TimeZone};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Written as `2026-12`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(try_from = "String", into = "String")]
#[schemars(with = "String")]
pub struct Month(Date);

impl Month {
    /// The month in which this moment falls there.
    pub fn at(now: Timestamp, zone: &TimeZone) -> Self {
        Self(now.to_zoned_datetime(zone.clone()).date().first_of_month())
    }

    pub const fn first(self) -> Date {
        self.0
    }

    /// The first day of the next one, which is not in this one any more.
    pub fn next(self) -> Result<Date, Refusal> {
        self.0.checked_add(1.month()).map_err(|e| far(&e))
    }

    /// The month before it, and nothing at the beginning of time.
    pub fn before(self) -> Option<Self> {
        self.0.checked_sub(1.month()).ok().map(Self)
    }

    /// Its first moment in this zone, and the first one after it.
    pub fn edges(self, zone: &TimeZone) -> Result<(Timestamp, Timestamp), Refusal> {
        Ok((start_of(self.0, zone)?, start_of(self.next()?, zone)?))
    }

    /// Such as `December 2026`.
    pub fn title(self) -> String {
        self.0.strftime("%B %Y").to_string()
    }
}

/// The first moment of a day in this zone.
pub(crate) fn start_of(day: Date, zone: &TimeZone) -> Result<Timestamp, Refusal> {
    day.to_zoned_datetime(zone.clone())
        .map(|day| day.timestamp())
        .map_err(|e| far(&e))
}

fn far(e: &jiff::Error) -> Refusal {
    Refusal::internal(format!("A month could not be counted: {e}"))
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.0.year(), self.0.month())
    }
}

impl FromStr for Month {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let wrong = || "write it such as 2026-12".to_owned();
        // A shorter year or a day behind it would be another month by mistake.
        if text.len() != 7 {
            return Err(wrong());
        }
        format!("{text}-01").parse().map(Self).map_err(|_| wrong())
    }
}

impl TryFrom<String> for Month {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<Month> for String {
    fn from(month: Month) -> Self {
        month.to_string()
    }
}
