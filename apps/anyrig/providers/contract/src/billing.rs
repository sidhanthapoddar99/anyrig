//! What an account has left and what its provider says that it cost.

use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::{Timestamp, civil::Date};

use crate::Failure;

/// An amount of something that an account pays with. Only dollars count against a cap, so units say what each
/// one is worth, or that nobody knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Amount {
    Usd(Usd),
    Units {
        /// Such as `compute units`.
        name: String,
        thousandths: u64,
        worth: Option<Worth>,
    },
}

/// What one unit is worth in dollars. A screen that shows the dollars says where that comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worth {
    pub each: Usd,
    /// Such as `the price of 100 units at Colab`.
    pub from: String,
}

impl Amount {
    /// In dollars, rounded up. `None` when nobody knows what a unit is worth, or when it does not fit. It is
    /// never a zero then, because a cap would let everything through.
    pub fn in_dollars(&self) -> Option<Usd> {
        match self {
            Self::Usd(usd) => Some(*usd),
            Self::Units {
                thousandths, worth, ..
            } => {
                let each = u128::from(worth.as_ref()?.each.micros());
                let micros = (each * u128::from(*thousandths)).div_ceil(1000);
                u64::try_from(micros).ok().map(Usd::from_micros)
            }
        }
    }
}

/// Money or credit on an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Balance {
    /// What the provider calls it.
    pub name: String,
    pub left: Amount,
    /// `None` when the provider does not say it, which is not the same as never.
    pub expires: Option<Timestamp>,
    pub as_of: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineKind {
    Use,
    Tax,
    /// A credit that paid for a part. It is taken away from the rest.
    Credit,
    Refund,
}

/// One line of the provider's bill. The amount of a credit or a refund is what it takes away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub day: Date,
    /// The provider's own word for it.
    pub what: String,
    pub kind: LineKind,
    pub amount: Usd,
    /// The provider's ID of the thing, where it says it.
    pub thing: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bill {
    pub lines: Vec<Line>,
    /// Until when the provider counted. What came later is missing and not free.
    pub counted_until: Option<Timestamp>,
    pub as_of: Timestamp,
}

#[async_trait]
pub trait Billing: Send + Sync {
    async fn balances(&self) -> Result<Vec<Balance>, Failure>;

    /// The bill from the first day up to the last one, which is not in it.
    async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure>;

    /// What asking for the bill costs by itself. A person is told before.
    fn price_of_asking(&self) -> Usd {
        Usd::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_are_dollars_only_when_somebody_said_what_one_is_worth() {
        let units = |thousandths, each: Option<u64>| Amount::Units {
            name: "compute units".to_owned(),
            thousandths,
            worth: each.map(|each| Worth {
                each: Usd::from_micros(each),
                from: "a test".to_owned(),
            }),
        };
        assert_eq!(units(1500, None).in_dollars(), None);
        let half = Usd::from_micros(150_000);
        assert_eq!(units(1500, Some(100_000)).in_dollars(), Some(half));
        // Rounded up, so that a cap is never passed by a part.
        assert_eq!(units(1, Some(1)).in_dollars(), Some(Usd::from_micros(1)));
        assert_eq!(units(u64::MAX, Some(u64::MAX)).in_dollars(), None);
    }
}
