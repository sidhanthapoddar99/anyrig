//! The names in a comparison: how far it goes, and what each difference is.

use schemars::JsonSchema;
use serde::Serialize;

/// How far the bill of one account can be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// The bill is final, and both stand side by side.
    Compared,
    /// Both stand side by side, and the provider may still change its bill.
    NotFinal,
    /// Nobody has asked the provider about this month yet.
    NotAsked,
    /// The provider cannot tell anyrig's servers apart, because its tags are not switched on for the bill.
    TagNotOn,
    /// There is no bill to compare with.
    Cannot,
}

impl State {
    pub const ALL: [Self; 5] = [
        Self::Compared,
        Self::NotFinal,
        Self::NotAsked,
        Self::TagNotOn,
        Self::Cannot,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            Self::Compared => "compared",
            Self::NotFinal => "not final",
            Self::NotAsked => "not asked",
            Self::TagNotOn => "tag not on",
            Self::Cannot => "no bill",
        }
    }
}

/// The name of a difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Name {
    FirstHour,
    OtherPrice,
    Traffic,
    Storage,
    /// What is kept was billed below its count.
    KeptForLess,
    /// The bill names something that is kept in no line.
    KeptWithoutLine,
    Tax,
    Credit,
    Refund,
    NotYet,
    /// Billed less by a provider that does not say until when it counted.
    PerhapsNotYet,
    /// Billed for something whose record cannot be read.
    Unread,
    Rounding,
    NotExplained,
}

impl Name {
    pub const fn title(self) -> &'static str {
        match self {
            Self::FirstHour => "First hour",
            Self::OtherPrice => "Another price",
            Self::Traffic => "Traffic",
            Self::Storage => "Left after a server",
            Self::KeptForLess => "Kept for less",
            Self::KeptWithoutLine => "Kept, and in no line",
            Self::Tax => "Tax",
            Self::Credit => "Credits",
            Self::Refund => "Refunds",
            Self::NotYet => "Not billed yet",
            Self::PerhapsNotYet => "Perhaps not billed yet",
            Self::Unread => "Records that cannot be read",
            Self::Rounding => "Rounding",
            Self::NotExplained => "Not explained",
        }
    }

    pub(super) const fn says(self) -> &'static str {
        match self {
            Self::FirstHour => {
                "anyrig counts an hour at least for a server, and the provider billed less."
            }
            Self::OtherPrice => {
                "The provider billed servers below the price that their start showed, such as with Spot or a discount."
            }
            Self::Traffic => {
                "Data that left the servers and the buckets. anyrig's count does not have it."
            }
            Self::Storage => {
                "Disks and addresses that stayed after their server. anyrig's count does not have them. See them: anyrig cost --still-billing"
            }
            Self::KeptForLess => {
                "anyrig counts a bucket, a snapshot and an image at the most it can be: its whole size, by the shortest month. The provider billed less."
            }
            Self::KeptWithoutLine => {
                "No line of the bill has the tag of these buckets, snapshots or images. They may stand in what is not told apart, still come, or be free."
            }
            Self::Tax => "Tax on the whole account. anyrig's count is without tax.",
            Self::Credit => "Credits that paid a part of the whole account's bill.",
            Self::Refund => "What the provider gave back on the whole account.",
            Self::NotYet => "What ran after the moment until which the provider had counted.",
            Self::PerhapsNotYet => {
                "The provider billed less and does not say until when it counted. So the rest may still come, or its price was lower."
            }
            Self::Unread => {
                "This computer made these servers or kept things and cannot read their records, so its count does not have them. See anyrig status."
            }
            Self::Rounding => "Every line of a bill is rounded.",
            Self::NotExplained => {
                "Nothing that anyrig knows for sure explains this. A server may run on, or its disk may have stayed. Look at the account: anyrig ps --all"
            }
        }
    }
}
