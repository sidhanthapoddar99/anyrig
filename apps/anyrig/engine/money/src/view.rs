//! Amounts as every screen gets them.

use anyrig_types::{
    money::Usd,
    units::{self, Rate},
    words,
};
use schemars::JsonSchema;
use serde::Serialize;

/// An amount in the unit that it is really in. The dollars of another unit never stand there without their
/// rate. No field can be set from outside, so that this always holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Shown {
    /// The number of units, with its decimals, such as `1520` or `12.5`.
    amount: String,
    /// `usd`, or the unit's own name.
    unit: String,
    /// In millionths of a dollar. Nothing when nobody knows what a unit is worth, which is not the same as 0.
    dollars: Option<Usd>,
    /// The rate behind the dollars. Nothing for an amount that is in dollars.
    worth: Option<Rate>,
    /// All of it in words, with the rate.
    text: String,
    #[serde(skip)]
    thousandths: Option<u64>,
}

impl Shown {
    pub fn dollars(amount: Usd) -> Self {
        Self {
            amount: amount.to_string().trim_start_matches('$').to_owned(),
            unit: "usd".to_owned(),
            dollars: Some(amount),
            worth: None,
            // Rounded down, because it is what is left of something.
            text: words::left(amount),
            thousandths: None,
        }
    }

    pub fn units(unit: &str, thousandths: u64, rate: Option<Rate>) -> Self {
        let dollars = rate.as_ref().and_then(|rate| rate.in_dollars(thousandths));
        Self {
            amount: units::number(thousandths).replace(',', ""),
            unit: unit.to_owned(),
            text: units::text(unit, thousandths, rate.as_ref()),
            dollars,
            worth: rate.filter(|_| dollars.is_some()),
            thousandths: Some(thousandths),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Such as `$212.00` or `1,520 compute units`, for where the rate stands beside it already.
    pub fn short(&self) -> String {
        match self.thousandths {
            Some(thousandths) => format!("{} {}", units::number(thousandths), self.unit),
            None => self.text.clone(),
        }
    }

    pub const fn in_dollars(&self) -> Option<Usd> {
        self.dollars
    }

    /// The number of its own unit: thousandths, or millionths of a dollar.
    pub(crate) fn number(&self) -> u64 {
        self.thousandths
            .unwrap_or_else(|| self.dollars.unwrap_or_default().micros())
    }

    pub(crate) fn is_nothing(&self) -> bool {
        self.number() == 0
    }

    /// Another number of the same unit at the same rate.
    pub(crate) fn same_unit(&self, number: u64) -> Self {
        match self.thousandths {
            Some(_) => Self::units(&self.unit, number, self.worth.clone()),
            None => Self::dollars(Usd::from_micros(number)),
        }
    }

    pub(crate) fn unit(&self) -> &str {
        &self.unit
    }
}

/// An amount of dollars that can go either way, such as a difference, or a month whose credits were larger than
/// its bill. Money elsewhere has no sign, because a cap must never meet a negative number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Net {
    /// In millionths of a dollar.
    pub amount: Usd,
    /// True when it is taken away.
    pub is_less: bool,
}

impl Net {
    /// Nothing when it does not fit.
    pub(crate) fn of(micros: i128) -> Option<Self> {
        Some(Self {
            amount: Usd::from_micros(u64::try_from(micros.unsigned_abs()).ok()?),
            is_less: micros < 0,
        })
    }

    /// Such as `$12.31` or `-$0.05`, in cents and rounded away from zero, so that no difference looks like
    /// none.
    pub fn text(self) -> String {
        let sign = if self.is_less && self.amount != Usd::ZERO {
            "-"
        } else {
            ""
        };
        format!("{sign}{}", words::cost(self.amount))
    }

    /// The same for a difference, with a plus where the bill is higher.
    pub fn signed(self) -> String {
        if self.is_less || self.amount == Usd::ZERO {
            return self.text();
        }
        format!("+{}", self.text())
    }
}
