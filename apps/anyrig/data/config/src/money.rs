//! What a person says about their credits and about what a unit is worth to them.

use anyrig_types::money::Usd;
use serde::{Deserialize, Serialize};

use crate::amount::dollars;

/// Where a rate of the person's own comes from, in the words of every screen.
pub const OWN_RATE: &str = "your own setting";

/// The unit that `rates.colab-unit` is about, as its provider calls it in an offer.
const COLAB_UNIT: &str = "compute units";

/// What one unit is worth to this person, where that is not what a list says. It stands only in the person's
/// own file: a project's file could open room under the caps with a low one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Rates {
    #[serde(rename = "colab-unit", deserialize_with = "dollars")]
    pub colab_unit: Option<Usd>,
}

impl Rates {
    /// The person's own rate for one of these units, when they set one.
    pub fn of(&self, unit: &str) -> Option<Usd> {
        self.colab_unit.filter(|_| unit == COLAB_UNIT)
    }

    /// A unit that is worth nothing would let every server through the caps.
    pub(crate) fn wrong(&self) -> Option<String> {
        (self.colab_unit == Some(Usd::ZERO)).then(|| "is 0".to_owned())
    }
}

/// When a person hears of a credit that expires.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Credits {
    /// So many days before the last one.
    pub warn_days: u32,
}

impl Default for Credits {
    fn default() -> Self {
        Self { warn_days: 30 }
    }
}

impl Credits {
    pub(crate) fn wrong(&self) -> Option<String> {
        let days = self.warn_days;
        (days == 0 || days > 365).then(|| format!("is {days}"))
    }
}
