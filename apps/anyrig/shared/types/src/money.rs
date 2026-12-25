//! Money, in millionths of a US dollar, because a price per second is far below a cent.

use std::fmt;

use jiff::SignedDuration;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// An amount in millionths of a US dollar. Every sum is checked: an amount that does not fit is
/// `None`, never a small wrong number that would slip under a cap.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(transparent)]
pub struct Usd(u64);

const MICROS: u64 = 1_000_000;
const SECONDS_PER_HOUR: u128 = 3600;
const GIB: u128 = 1024 * 1024 * 1024;

impl Usd {
    pub const ZERO: Self = Self(0);

    pub const fn from_micros(micros: u64) -> Self {
        Self(micros)
    }

    pub const fn micros(self) -> u64 {
        self.0
    }

    /// Reads an amount such as `12`, `0.35` or `1.234567`. More than six decimals, a sign or an
    /// exponent is refused, because a cap must mean exactly what the person wrote.
    pub fn parse(text: &str) -> Option<Self> {
        let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if !digits(whole) || !digits(part) || part.len() > 6 {
            return None;
        }
        let part: u64 = format!("{part:0<6}").parse().ok()?;
        let whole: u64 = whole.parse().ok()?;
        whole.checked_mul(MICROS)?.checked_add(part).map(Self)
    }

    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).map(Self)
    }

    /// What is left of it once `other` is taken away, and nothing when `other` is larger.
    pub const fn less(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }

    /// What this price per hour costs over `time`, rounded up, so an estimate is never too low. A
    /// negative time costs nothing.
    pub fn per_hour_for(self, time: SignedDuration) -> Option<Self> {
        let seconds =
            u128::try_from(time.as_secs()).unwrap_or(0) + u128::from(time.subsec_nanos() > 0);
        let micros = (u128::from(self.0) * seconds).div_ceil(SECONDS_PER_HOUR);
        u64::try_from(micros).ok().map(Self)
    }

    /// What this price per GiB costs for so many bytes, rounded up. One that is too large to count becomes the largest
    /// there is, so that no cap lets it through.
    pub fn per_gib_for(self, bytes: u64) -> Self {
        let all = (u128::from(self.0) * u128::from(bytes)).div_ceil(GIB);
        Self(u64::try_from(all).unwrap_or(u64::MAX))
    }
}

impl fmt::Display for Usd {
    /// Cents at least, and more decimals only when the amount has them: `$2.00`, `$0.0104`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let part = format!("{:06}", self.0 % MICROS);
        let part = part.trim_end_matches('0');
        write!(f, "${}.{part:0<2}", self.0 / MICROS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_exact_amounts() {
        assert_eq!(Usd::parse("12"), Some(Usd(12_000_000)));
        assert_eq!(Usd::parse("0.35"), Some(Usd(350_000)));
        assert_eq!(Usd::parse("1.234567"), Some(Usd(1_234_567)));
        for wrong in [
            "",
            ".",
            "1.",
            ".5",
            "-1",
            "+1",
            "1e3",
            "1.2345678",
            "1,5",
            "99999999999999999999",
        ] {
            assert_eq!(Usd::parse(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn rounds_a_cost_up() {
        let price = Usd(100);
        assert_eq!(
            price.per_hour_for(SignedDuration::from_secs(1)),
            Some(Usd(1))
        );
        assert_eq!(
            price.per_hour_for(SignedDuration::from_hours(2)),
            Some(Usd(200))
        );
        assert_eq!(
            price.per_hour_for(SignedDuration::from_millis(500)),
            Some(Usd(1))
        );
        assert_eq!(
            price.per_hour_for(SignedDuration::from_secs(-5)),
            Some(Usd::ZERO)
        );
        assert_eq!(
            Usd(u64::MAX).per_hour_for(SignedDuration::from_hours(2)),
            None
        );
    }

    #[test]
    fn prints_cents_and_smaller_parts() {
        assert_eq!(Usd(2_000_000).to_string(), "$2.00");
        assert_eq!(Usd(10_400).to_string(), "$0.0104");
        assert_eq!(Usd(1_500_000).to_string(), "$1.50");
    }
}
