//! Money, times and sizes in the words that people read. Every face uses these, so one amount never looks
//! like two.

use jiff::{SignedDuration, Timestamp, tz::TimeZone};

use crate::money::Usd;

const MICROS_PER_CENT: u64 = 10_000;

/// A cost in cents, rounded up, so it is never shown lower than it is.
pub fn cost(amount: Usd) -> String {
    let cents = amount.micros().div_ceil(MICROS_PER_CENT);
    format!("${}.{:02}", grouped(cents / 100), cents % 100)
}

/// What is left of a cap, in cents and rounded down, because more than that is not there.
pub fn left(amount: Usd) -> String {
    let cents = amount.micros() / MICROS_PER_CENT;
    format!("${}.{:02}", grouped(cents / 100), cents % 100)
}

/// A price per hour, with every decimal it has.
pub fn price(amount: Usd) -> String {
    format!("{amount}/h")
}

pub(crate) fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// A length of time by its two largest parts: `2h 24m`, `4m 12s`, `3d 5h`.
pub fn span(time: SignedDuration) -> String {
    let seconds = time.as_secs().max(0);
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => format!("{seconds}s"),
        (0, 0, _) if minutes < 10 => format!("{minutes}m {:02}s", seconds % 60),
        (0, 0, _) => format!("{minutes}m"),
        (0, _, _) => format!("{hours}h {minutes:02}m"),
        _ => format!("{days}d {hours}h"),
    }
}

/// Such as `212h 10m`, because a month of servers is counted in hours.
pub fn hours(seconds: u64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    if hours == 0 {
        return span(SignedDuration::from_secs(
            i64::try_from(seconds).unwrap_or(i64::MAX),
        ));
    }
    format!("{hours}h {minutes:02}m")
}

pub fn bytes(count: u64) -> String {
    const UNITS: [(u64, &str); 4] = [
        (1_000_000_000_000, "TB"),
        (1_000_000_000, "GB"),
        (1_000_000, "MB"),
        (1_000, "kB"),
    ];
    for (size, unit) in UNITS {
        if count >= size {
            let tenths = count / (size / 10);
            return format!("{}.{} {unit}", tenths / 10, tenths % 10);
        }
    }
    format!("{count} B")
}

/// `1 server`, `2 servers`.
pub fn count(number: usize, one: &str) -> String {
    format!("{number} {one}{}", if number == 1 { "" } else { "s" })
}

/// A name or a command as it may stand on one line. A control character in it could change the terminal
/// or the width, so each one becomes a space.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Whether nobody would see this character, or it changes how the ones beside it are read. In a text that
/// somebody else wrote it can only hide something.
pub fn is_unseen(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{61c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0d}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

/// A text that somebody else wrote, as it may stand on one line. Each character that nobody would see becomes
/// `?`, so that it is seen.
pub fn plain(text: &str) -> String {
    text.chars()
        .map(|c| if is_unseen(c) { '?' } else { c })
        .collect()
}

/// How this person reads a time of day, and where.
#[derive(Clone, Debug)]
pub struct Times {
    pub zone: TimeZone,
    pub twelve_hours: bool,
}

impl Times {
    pub fn clock(&self, at: Timestamp) -> String {
        let form = if self.twelve_hours {
            "%-I:%M %p"
        } else {
            "%H:%M"
        };
        self.write(at, form)
    }

    pub fn day(&self, at: Timestamp) -> String {
        self.write(at, "%a %-d %b")
    }

    pub fn month(&self, at: Timestamp) -> String {
        self.write(at, "%B %Y")
    }

    /// The time alone for today, and the day before it otherwise.
    pub fn when(&self, at: Timestamp, now: Timestamp) -> String {
        let (day, today) = (
            at.to_zoned_datetime(self.zone.clone()).date(),
            now.to_zoned_datetime(self.zone.clone()).date(),
        );
        if day == today {
            return self.clock(at);
        }
        let form = if day.year() == today.year() {
            "%-d %b"
        } else {
            "%-d %b %Y"
        };
        format!("{} {}", self.write(at, form), self.clock(at))
    }

    /// With everything, for the details.
    pub fn whole(&self, at: Timestamp) -> String {
        format!("{} {}", self.write(at, "%a %-d %b %Y,"), self.clock(at))
    }

    fn write(&self, at: Timestamp, form: &str) -> String {
        at.to_zoned_datetime(self.zone.clone())
            .strftime(form)
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cost_is_never_shown_lower_than_it_is() {
        for (micros, text) in [
            (0, "$0.00"),
            (1, "$0.01"),
            (12_304_567, "$12.31"),
            (1_234_567_890_000, "$1,234,567.89"),
        ] {
            assert_eq!(cost(Usd::from_micros(micros)), text);
        }
        assert_eq!(left(Usd::from_micros(12_309_999)), "$12.30");
        assert_eq!(price(Usd::from_micros(1_642_240)), "$1.64224/h");
    }

    #[test]
    fn a_time_is_told_by_its_two_largest_parts() {
        for (seconds, text) in [
            (-5, "0s"),
            (59, "59s"),
            (252, "4m 12s"),
            (1700, "28m"),
            (8640, "2h 24m"),
            (277_200, "3d 5h"),
        ] {
            assert_eq!(span(SignedDuration::from_secs(seconds)), text);
        }
        assert_eq!(bytes(48_213_991), "48.2 MB");
        assert_eq!(bytes(999), "999 B");
    }

    #[test]
    fn a_control_character_never_reaches_the_terminal() {
        assert_eq!(clean("a\u{1b}[31mb\tc"), "a [31mb c");
    }

    #[test]
    fn a_time_of_day_follows_the_setting() {
        let at: Timestamp = "2026-12-25T14:05:00Z".parse().expect("a time");
        let now: Timestamp = "2026-12-26T09:00:00Z".parse().expect("a time");
        let times = |twelve_hours| Times {
            zone: TimeZone::UTC,
            twelve_hours,
        };
        assert_eq!(times(false).when(at, now), "25 Dec 14:05");
        assert_eq!(times(true).when(at, at), "2:05 PM");
    }
}
