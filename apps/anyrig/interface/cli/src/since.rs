//! Where a list of what happened begins, as an option says it.

use std::str::FromStr;

use anyrig_types::cause::{Cause, Refusal};
use jiff::{Span, Timestamp, civil::Date, tz::TimeZone};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Since {
    /// This long ago.
    Ago(Span),
    /// The start of this day, where the person is.
    Day(Date),
}

pub(crate) fn since(text: &str) -> Result<Since, String> {
    if let Ok(day) = Date::from_str(text) {
        return Ok(Since::Day(day));
    }
    Span::from_str(text)
        .ok()
        .filter(|span| span.is_positive())
        .map(Since::Ago)
        .ok_or_else(|| "write it such as 24h, 7d or 2026-12-01".to_owned())
}

impl Since {
    pub(crate) fn at(self, now: Timestamp, zone: &TimeZone) -> Result<Timestamp, Refusal> {
        let from = match self {
            Self::Ago(span) => now.to_zoned_datetime(zone.clone()).checked_sub(span),
            Self::Day(day) => day.to_zoned_datetime(zone.clone()),
        };
        from.map(|from| from.timestamp()).map_err(|_| {
            Refusal::new(
                Cause::Usage,
                "The time behind --since is too far away",
                "Give a later one",
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_begins_so_long_ago_or_on_a_day() {
        let zone = TimeZone::get("Asia/Kolkata").expect("a zone");
        let now = "2026-12-25T12:00:00Z".parse().expect("a time");
        for (text, from) in [
            ("24h", "2026-12-24T12:00:00Z"),
            ("7d", "2026-12-18T12:00:00Z"),
            ("2026-12-01", "2026-11-30T18:30:00Z"),
        ] {
            let since = since(text).expect(text).at(now, &zone);
            assert_eq!(since, Ok(from.parse().expect("a time")), "{text}");
        }
        for wrong in ["", "7", "-7d", "yesterday"] {
            since(wrong).expect_err(wrong);
        }
    }
}
