//! Dollars, as a person writes them.

use std::fmt;

use anyrig_types::money::Usd;
use serde::{Deserializer, de};

/// The largest amount, in dollars. Every answer holds money as a number of millionths, and a reader of JSON
/// counts exactly only up to 2^53. Above that a screen would show another amount, or none.
pub(crate) const MOST_DOLLARS: u64 = 9_007_199_254;

/// An amount of dollars, as a person writes it.
pub(crate) enum Amount {
    Good(Usd),
    TooMuch,
    Wrong,
}

impl Amount {
    pub(crate) fn of(text: &str) -> Self {
        // Digits that do not fit are too many of them, and not a wrong amount.
        let too_long = || {
            let whole = text.split_once('.').map_or(text, |(whole, _)| whole);
            whole.trim_start_matches('0').len() > 10
                && text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        };
        match Usd::parse(text) {
            Some(usd) if usd.micros() <= MOST_DOLLARS * 1_000_000 => Self::Good(usd),
            Some(_) => Self::TooMuch,
            None if too_long() => Self::TooMuch,
            None => Self::Wrong,
        }
    }
}

/// Reads an amount of dollars exactly as it was written: `20`, `0.35` or `"0.35"`.
pub(crate) fn dollars<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Usd>, D::Error> {
    struct Dollars;
    impl de::Visitor<'_> for Dollars {
        type Value = Option<Usd>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an amount of US dollars, such as 20 or 0.35")
        }

        fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
            self.visit_str(&value.to_string())
        }

        fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
            self.visit_str(&value.to_string())
        }

        fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
            match Amount::of(value) {
                Amount::Good(usd) => Ok(Some(usd)),
                Amount::TooMuch => Err(E::custom(format!(
                    "this is more than anyrig can count, which is {MOST_DOLLARS} dollars"
                ))),
                Amount::Wrong => Err(E::invalid_value(de::Unexpected::Str(value), &self)),
            }
        }
    }
    deserializer.deserialize_any(Dollars)
}
