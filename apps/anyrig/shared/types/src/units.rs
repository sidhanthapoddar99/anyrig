//! Amounts of what is no dollar, such as compute units. They are kept in thousandths and never added to
//! dollars, and nothing here turns one into dollars without saying at which rate.

use jiff::{SignedDuration, civil::Date};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    money::Usd,
    words::{cost, grouped},
};

const SECONDS_PER_HOUR: u128 = 3600;

/// Every unit that an account may pay with beside dollars, as every screen calls it.
pub const NAMES: [&str; 3] = ["compute units", "ACT", "AKT"];

/// What an hour of a server costs in the unit that its account really pays with, as its offer said at the
/// start. A later rate changes nothing about a server that was started before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OwnPrice {
    /// Such as `compute units`.
    pub unit: String,
    /// Thousandths of a unit in an hour.
    pub thousandths_per_hour: u64,
}

impl OwnPrice {
    /// What `time` costs, in thousandths of a unit and rounded up, so that no cap is passed by a part. Nothing
    /// when it does not fit. A negative time costs nothing.
    pub fn for_time(&self, time: SignedDuration) -> Option<u64> {
        let seconds =
            u128::try_from(time.as_secs()).unwrap_or(0) + u128::from(time.subsec_nanos() > 0);
        let all = u128::from(self.thousandths_per_hour) * seconds;
        u64::try_from(all.div_ceil(SECONDS_PER_HOUR)).ok()
    }
}

/// What one unit is worth in dollars, and who says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Rate {
    pub each: Usd,
    /// Such as `the price of 100 units at Colab`.
    pub from: String,
    /// The day of that rate. Nothing when it is fixed or when a person set it.
    #[schemars(with = "Option<String>")]
    pub as_of: Option<Date>,
}

impl Rate {
    /// In dollars, rounded up. Nothing when it does not fit.
    pub fn in_dollars(&self, thousandths: u64) -> Option<Usd> {
        let micros = u128::from(self.each.micros()) * u128::from(thousandths);
        u64::try_from(micros.div_ceil(1000))
            .ok()
            .map(Usd::from_micros)
    }
}

/// A number of units with its decimals, such as `1,520` or `12.5`.
pub fn number(thousandths: u64) -> String {
    let whole = grouped(thousandths / 1000);
    let part = format!("{:03}", thousandths % 1000);
    match part.trim_end_matches('0') {
        "" => whole,
        part => format!("{whole}.{part}"),
    }
}

/// Such as `1,520 compute units, about $151.85 at $0.0999 each (the price of 100 units at Colab, 25 Dec 2026)`.
/// The dollars never stand there without their rate.
pub fn text(unit: &str, thousandths: u64, rate: Option<&Rate>) -> String {
    let units = format!("{} {unit}", number(thousandths));
    let known = rate.and_then(|rate| Some((rate, rate.in_dollars(thousandths)?)));
    let Some((rate, dollars)) = known else {
        return format!("{units}, no dollar value known");
    };
    let Rate { each, from, as_of } = rate;
    let dollars = cost(dollars);
    match as_of {
        Some(day) => format!(
            "{units}, about {dollars} at {each} each ({from}, {})",
            day.strftime("%-d %b %Y")
        ),
        None => format!("{units}, {dollars} at {each} each ({from})"),
    }
}

/// Reads an amount of units such as `200` or `12.5`, in thousandths. More than three decimals, a sign or an
/// exponent is refused, because a cap must mean exactly what the person wrote.
pub fn parse(text: &str) -> Option<u64> {
    let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || !digits(part) || part.len() > 3 {
        return None;
    }
    let part: u64 = format!("{part:0<3}").parse().ok()?;
    let whole: u64 = whole.parse().ok()?;
    whole.checked_mul(1000)?.checked_add(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dollars_never_stand_without_their_rate() {
        let rate = |micros, as_of: Option<&str>| Rate {
            each: Usd::from_micros(micros),
            from: "a test".to_owned(),
            as_of: as_of.map(|day| day.parse().expect("a day")),
        };
        let listed = rate(99_900, Some("2026-12-25"));
        assert_eq!(
            text("compute units", 1_520_000, Some(&listed)),
            "1,520 compute units, about $151.85 at $0.0999 each (a test, 25 Dec 2026)"
        );
        assert_eq!(
            text("ACT", 12_500, Some(&rate(1_000_000, None))),
            "12.5 ACT, $12.50 at $1.00 each (a test)"
        );
        assert_eq!(text("AKT", 40_000, None), "40 AKT, no dollar value known");
    }

    #[test]
    fn a_part_of_a_unit_is_never_lost() {
        let price = OwnPrice {
            unit: "compute units".to_owned(),
            thousandths_per_hour: 1_760,
        };
        assert_eq!(price.for_time(SignedDuration::from_hours(2)), Some(3_520));
        assert_eq!(price.for_time(SignedDuration::from_secs(1)), Some(1));
        assert_eq!(parse("12.5"), Some(12_500));
        for wrong in ["", "-1", "1e3", "1.2345", "1,5"] {
            assert_eq!(parse(wrong), None, "{wrong:?}");
        }
    }
}
