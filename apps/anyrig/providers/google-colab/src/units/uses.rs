//! What each type is and how many compute units an hour of it uses.
//!
//! Google publishes neither, so every number here comes from people who used Colab. A cap takes the highest one
//! that anybody reported, also when nobody measured it, because a lower one would open room that is not there.
//! Most measurements are far below: 1.15 to 1.19 units for a T4 in 2026, 1.94 for an L4, 5.3 to 11.5 for an A100.

use anyrig_provider_contract::{Amount, Worth};
use anyrig_types::{money::Usd, specs::Gpus};
use jiff::civil::{Date, date};

/// What an account of Colab pays with.
pub(crate) const UNITS: &str = "compute units";
/// $9.99 for 100 units that are bought on their own.
const EACH: Usd = Usd::from_micros(99_900);
const EACH_FROM: &str = "the price of 100 units at Colab";
const EACH_AS_OF: Date = date(2026, 12, 25);

/// How sure the number of units is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sure {
    /// Somebody read it off their own account.
    Measured,
    /// Somebody wrote it, and did not say how they know it.
    Reported,
}

/// One type that anyrig can start, because the most that it uses is known.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Use {
    /// As a person types it.
    pub(crate) name: &'static str,
    pub(crate) card: Option<Card>,
    pub(crate) thousandths_per_hour: u64,
    pub(crate) sure: Sure,
    /// The month in which the number was reported.
    pub(crate) seen: &'static str,
}

/// A graphics card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Card {
    /// The name that `nvidia-smi` shows for it holds this.
    pub(crate) model: &'static str,
    /// The size that its maker gives.
    pub(crate) memory_gib: u64,
}

impl Card {
    const fn new(model: &'static str, memory_gib: u64) -> Option<Self> {
        Some(Self { model, memory_gib })
    }

    pub(crate) const fn memory_mib(self) -> u64 {
        self.memory_gib * 1024
    }
}

const ALL: [Use; 9] = [
    of("cpu", None, 80, Sure::Measured, "November 2026"),
    of("cpu-highmem", None, 140, Sure::Measured, "2024"),
    of("t4", Card::new("T4", 16), 1_760, Sure::Reported, "2026"),
    of(
        "t4-highmem",
        Card::new("T4", 16),
        1_760,
        Sure::Reported,
        "2026",
    ),
    of("l4", Card::new("L4", 24), 4_800, Sure::Reported, "2026"),
    of(
        "g4",
        Card::new("RTX PRO 6000", 96),
        11_200,
        Sure::Reported,
        "December 2026",
    ),
    of(
        "a100",
        Card::new("A100", 40),
        13_100,
        Sure::Reported,
        "December 2026",
    ),
    of(
        "a100-highmem",
        Card::new("A100", 80),
        13_100,
        Sure::Reported,
        "December 2026",
    ),
    of(
        "h100",
        Card::new("H100", 80),
        18_500,
        Sure::Reported,
        "2026",
    ),
];

const fn of(
    name: &'static str,
    card: Option<Card>,
    thousandths_per_hour: u64,
    sure: Sure,
    seen: &'static str,
) -> Use {
    Use {
        name,
        card,
        thousandths_per_hour,
        sure,
        seen,
    }
}

impl Use {
    /// `None` for a type of which nobody has said what it uses. It cannot be reserved for, so it is not started.
    pub(crate) fn named(name: &str) -> Option<&'static Self> {
        ALL.iter().find(|one| one.name == name)
    }

    /// The higher use of the machine that was asked for and the one that came. One that nobody can name is taken for
    /// the dearest of all.
    pub(crate) fn higher(asked: &Self, came: Option<&str>) -> u64 {
        let came = came
            .and_then(Self::named)
            .map(|one| one.thousandths_per_hour);
        let dearest = ALL.iter().map(|one| one.thousandths_per_hour).max();
        asked
            .thousandths_per_hour
            .max(came.or(dearest).unwrap_or(u64::MAX))
    }

    pub(crate) fn units_per_hour(&self) -> Amount {
        units(self.thousandths_per_hour)
    }

    /// Rounded up, and `None` when it does not fit.
    pub(crate) fn price_per_hour(&self) -> Option<Usd> {
        self.units_per_hour().in_dollars()
    }

    pub(crate) fn gpus(&self) -> Gpus {
        self.card.map_or(Gpus::NONE, |card| Gpus {
            count: 1,
            model: Some(card.model.to_owned()),
            memory_mib: Some(card.memory_mib()),
        })
    }

    /// Where the number comes from, for a person who wonders about it.
    pub(crate) fn source(&self) -> String {
        let how = match self.sure {
            Sure::Measured => "measured",
            Sure::Reported => "reported, and the highest that anybody named",
        };
        format!("use {how} by people in {}, and not by Google", self.seen)
    }
}

/// So many thousandths of a unit, with what one is worth.
pub(crate) fn units(thousandths: u64) -> Amount {
    Amount::Units {
        name: UNITS.to_owned(),
        thousandths,
        worth: Some(Worth {
            each: EACH,
            from: EACH_FROM.to_owned(),
            as_of: Some(EACH_AS_OF),
        }),
    }
}

/// `1,183.2` units are written as `1183.20`, the way Google's own command shows them.
pub(crate) fn shown(thousandths: u64) -> String {
    // Rounded up, so that a small use is never shown as none.
    let hundredths = thousandths.div_ceil(10);
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_type_costs_its_units_at_the_list_price() {
        let micros = |name: &str| {
            let price = Use::named(name).and_then(Use::price_per_hour);
            price.map(Usd::micros)
        };
        for (name, dollars) in [
            ("cpu", 7_992),
            ("cpu-highmem", 13_986),
            ("t4", 175_824),
            ("t4-highmem", 175_824),
            ("l4", 479_520),
            ("a100", 1_308_690),
            ("a100-highmem", 1_308_690),
            ("g4", 1_118_880),
            ("h100", 1_848_150),
        ] {
            assert_eq!(micros(name), Some(dollars), "{name}");
        }
        assert_eq!(micros("b200"), None);
    }

    #[test]
    fn the_smallest_use_is_never_nothing() {
        assert_eq!(units(1).in_dollars(), Some(Usd::from_micros(100)));
        assert_eq!(shown(1), "0.01");
        assert_eq!(shown(1_183_200), "1183.20");
    }
}
