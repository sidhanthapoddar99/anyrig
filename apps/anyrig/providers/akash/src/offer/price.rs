//! From dollars an hour to what a block may cost, and back.
//!
//! Akash charges for each block and not for time. Every number is rounded so that a person never pays more than
//! was shown: down on the way to the network, and up on the way back.

use anyrig_types::money::Usd;

/// More blocks than the network makes in an hour. It makes about 610 to 618. A faster network makes the same
/// lease dearer, so the caps hold only while this is the higher number, and `blocks.rs` looks after that.
pub(crate) const BLOCKS_AN_HOUR_AT_MOST: u64 = 660;
/// The only coin that is counted. It is tied to the dollar: a million of these is one dollar. AKT moves, and is
/// never turned into dollars here.
pub(crate) const COIN: &str = "uact";
/// The highest bid of the last month is for a machine with nearly no CPU, so a tenth is added, and twice what
/// the Console estimates for the rest. A limit that is too low brings no bid at all.
const GPU_TENTHS: u128 = 11;
const REST_TIMES: u128 = 2;
/// The Console estimates CPU, memory and disk for a month of this many hours.
const HOURS_IN_A_MONTH: u128 = 730;
const CENT: u128 = 10_000;
/// A price above this, for a month or an hour, is a mistake in the answer.
const HIGHEST: f64 = 1e6;

/// A number of dollars in an answer, in millionths and rounded up. `None` for what cannot be a price, such as
/// a zero, because nothing here is free.
pub(crate) fn dollars(number: f64) -> Option<u64> {
    if !number.is_finite() || number <= 0.0 || number > HIGHEST {
        return None;
    }
    let micros = (number * 1e6).ceil();
    // It is between 1 and 10^12, so it fits whole.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked above"
    )]
    let micros = micros as u64;
    Some(micros)
}

/// The most that an hour may cost: `gpu` for one GPU in an hour, and `rest` for the CPUs, the memory and the
/// disk in a month, both in millionths. Rounded up to a whole cent.
pub(crate) fn ceiling(gpus: Option<(u32, u64)>, rest: u64) -> Option<Usd> {
    let gpus = gpus.map_or(0, |(count, hour)| {
        (u128::from(count) * u128::from(hour) * GPU_TENTHS).div_ceil(10)
    });
    let rest = (u128::from(rest) * REST_TIMES).div_ceil(HOURS_IN_A_MONTH);
    let cents = (gpus + rest).div_ceil(CENT);
    u64::try_from(cents * CENT).ok().map(Usd::from_micros)
}

/// What a block may cost so that an hour never costs more than this. `None` when that is less than the
/// smallest coin.
pub(crate) fn per_block(hour: Usd) -> Option<u64> {
    let amount = hour.micros() / BLOCKS_AN_HOUR_AT_MOST;
    (amount > 0).then_some(amount)
}

/// An amount of coins, in millionths of one, because the network writes them with a part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Coins(u128);

const PART: u128 = 1_000_000;

impl Coins {
    pub(crate) fn whole(amount: u64) -> Self {
        Self(u128::from(amount) * PART)
    }

    /// Reads `924.500000000000000000`. What lies below a millionth of a coin counts as a whole one of these
    /// when `up`. `None` for everything that is no plain number.
    fn parse(text: &str, up: bool) -> Option<Self> {
        let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
        let digits =
            |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        if !digits(whole) || !digits(part) || whole.len() > 20 {
            return None;
        }
        let (kept, below) = part.split_at(part.len().min(6));
        let kept: u128 = format!("{kept:0<6}").parse().ok()?;
        let more = up && below.bytes().any(|byte| byte != b'0');
        let whole: u128 = whole.parse().ok()?;
        Some(Self(whole * PART + kept + u128::from(more)))
    }

    /// A price, or what was spent.
    pub(crate) fn spent(text: &str) -> Option<Self> {
        Self::parse(text, true)
    }

    /// What there is to spend.
    pub(crate) fn left(text: &str) -> Option<Self> {
        Self::parse(text, false)
    }

    pub(crate) fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub(crate) fn thousandths(self) -> Option<u64> {
        u64::try_from(self.0 / 1000).ok()
    }

    pub(crate) fn and(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    /// As dollars, rounded up.
    pub(crate) fn dollars_up(self) -> Option<Usd> {
        u64::try_from(self.0.div_ceil(PART))
            .ok()
            .map(Usd::from_micros)
    }

    pub(crate) fn dollars_down(self) -> Option<Usd> {
        u64::try_from(self.0 / PART).ok().map(Usd::from_micros)
    }

    /// As the price of a block: the most that an hour of it costs.
    pub(crate) fn per_hour(self) -> Option<Usd> {
        let hour = self.0.checked_mul(u128::from(BLOCKS_AN_HOUR_AT_MOST))?;
        Self(hour).dollars_up()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_a_ceiling_in_whole_cents() {
        // One RTX 4090 at $0.34, and $87.54 a month for 8 CPUs, 32 GiB and 100 GiB.
        let gpu = dollars(0.34).expect("a price");
        let rest = dollars(87.54).expect("a price");
        let hour = ceiling(Some((1, gpu)), rest).expect("a price");
        assert_eq!(hour, Usd::from_micros(620_000));
        assert_eq!(per_block(hour), Some(939));
        for wrong in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e12] {
            assert_eq!(dollars(wrong), None);
        }
    }

    #[test]
    fn an_hour_never_costs_more_than_was_shown() {
        for micros in [660, 10_000, 620_000, 619_999, 3_160_000, 25_280_001] {
            let shown = Usd::from_micros(micros);
            let block = per_block(shown).expect("a price of a block");
            assert!(Coins::whole(block).per_hour().expect("an hour") <= shown);
        }
        assert_eq!(per_block(Usd::from_micros(659)), None);
    }

    #[test]
    fn amounts_are_rounded_to_the_side_that_is_safe() {
        let price = Coins::spent("924.500000000000000000").expect("a price");
        assert_eq!(price.per_hour(), Some(Usd::from_micros(610_170)));
        let tiny = "1.000000000000000001";
        assert_eq!(
            Coins::spent(tiny).and_then(Coins::dollars_up),
            Some(Usd::from_micros(2))
        );
        assert_eq!(
            Coins::left("1.999999999").and_then(Coins::dollars_down),
            Some(Usd::from_micros(1))
        );
        for wrong in ["", ".", "1.", "-1", "1e9", "1,5", "nan"] {
            assert_eq!(Coins::spent(wrong), None, "{wrong:?}");
        }
    }
}
