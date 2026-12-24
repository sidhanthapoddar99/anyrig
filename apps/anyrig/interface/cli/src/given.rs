//! What stands behind an option: a time, an amount, a label or a name. A value that could be a mistake is
//! refused here, such as an empty one, which is most likely a variable that was never set.

use std::{collections::BTreeMap, str::FromStr};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
};
use jiff::{SignedDuration, Span, Timestamp, civil::Date, tz::TimeZone};

/// Longer than any name, and short enough for a list.
const LONGEST: usize = 200;

pub(crate) fn word(text: &str) -> Result<String, String> {
    if text.trim().is_empty() {
        Err("it is empty".to_owned())
    } else if text.chars().any(char::is_control) {
        Err("it holds a character that nobody can see".to_owned())
    } else if text.len() > LONGEST {
        Err(format!("it is longer than {LONGEST} letters"))
    } else {
        Ok(text.to_owned())
    }
}

/// A name for a server. One that looks like an ID could name two servers at once.
pub(crate) fn name(text: &str) -> Result<String, String> {
    if text.parse::<RecordId>().is_ok() {
        return Err("it is written like the ID of a server".to_owned());
    }
    word(text)
}

pub(crate) fn label(text: &str) -> Result<(String, String), String> {
    let (name, value) = text
        .split_once('=')
        .ok_or("write it as NAME=VALUE, such as run=7")?;
    let part = |what: &str, text| word(text).map_err(|why| format!("its {what} is wrong: {why}"));
    Ok((part("name", name)?, part("value", value)?))
}

/// The labels by their names. The same name twice is refused, because no server has two values for one.
pub(crate) fn labels(given: &[(String, String)]) -> Result<BTreeMap<String, String>, Refusal> {
    let mut labels = BTreeMap::new();
    for (name, value) in given {
        if let Some(first) = labels.insert(name.clone(), value.clone()) {
            return Err(Refusal::new(
                Cause::Usage,
                format!("The label {name} is given twice, as {first} and as {value}"),
                "Give each label once",
            ));
        }
    }
    Ok(labels)
}

pub(crate) fn time(text: &str) -> Result<SignedDuration, String> {
    SignedDuration::from_str(text)
        .ok()
        .filter(SignedDuration::is_positive)
        .ok_or_else(|| "write it such as 2h, 90m or 1h30m".to_owned())
}

pub(crate) fn dollars(text: &str) -> Result<Usd, String> {
    Usd::parse(text)
        .ok_or_else(|| "write it as an amount of US dollars, such as 5 or 0.75".to_owned())
}

/// Where a list of what happened begins.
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
    fn a_time_is_a_length_and_nothing_else() {
        for (text, minutes) in [("2h", 120), ("90m", 90), ("1h30m", 90), ("1h 30m", 90)] {
            assert_eq!(time(text), Ok(SignedDuration::from_mins(minutes)), "{text}");
        }
        for wrong in [
            "",
            "2",
            "-2h",
            "2h ago",
            "0h",
            "2 apples",
            "1d",
            "2026-12-25",
        ] {
            time(wrong).expect_err(wrong);
        }
    }

    #[test]
    fn a_label_has_a_name_and_a_value() {
        assert_eq!(label("run=7"), Ok(("run".to_owned(), "7".to_owned())));
        assert_eq!(label("a=b=c"), Ok(("a".to_owned(), "b=c".to_owned())));
        for wrong in ["", "run", "run=", "=7", "run= ", "run=\u{1b}[31m"] {
            label(wrong).expect_err(wrong);
        }
        let twice = [label("run=7"), label("run=8")].map(|one| one.expect("a label"));
        assert_eq!(labels(&twice).expect_err("two values").cause, Cause::Usage);
    }

    #[test]
    fn a_name_is_no_id_and_shows_as_it_is() {
        let id = RecordId::from_parts(1, [1; 10]);
        for wrong in [id.as_str(), "", "  ", "a\nb", &"a".repeat(LONGEST + 1)] {
            name(wrong).expect_err(wrong);
        }
        assert_eq!(name("loom bench"), Ok("loom bench".to_owned()));
    }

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
