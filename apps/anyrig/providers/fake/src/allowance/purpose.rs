//! What each question to the fake cloud is for, and its name in the budget of calls.

use anyrig_base::budget::Purpose;

use crate::Operation;

impl Operation {
    /// Why anyrig asks this, as the providers with an account sort their calls.
    pub(super) const fn purpose(self) -> Purpose {
        match self {
            Self::Offers
            | Self::Everything
            | Self::LookMany
            | Self::Quotas
            | Self::Reservations
            | Self::Bill
            | Self::Balances
            | Self::Regions
            | Self::Prices => Purpose::Look,
            Self::Start | Self::MayStart => Purpose::Change,
            // An end asks first which account the login opens.
            Self::Account
            | Self::Find
            | Self::MayStillCome
            | Self::Look
            | Self::Address
            | Self::ProveEnd
            | Self::MoveEnd
            | Self::LastsUntil
            | Self::NoteEnd
            | Self::MarkProved
            | Self::End
            | Self::IsGone
            | Self::Link
            | Self::LinkRead => Purpose::End,
        }
    }

    pub(super) const fn word(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Offers => "offers",
            Self::MayStart => "may-start",
            Self::Everything => "everything",
            Self::Start => "start",
            Self::Find => "find",
            Self::Look => "look",
            Self::LookMany => "look-many",
            Self::Address => "address",
            Self::ProveEnd => "prove-end",
            Self::MoveEnd => "move-end",
            Self::LastsUntil => "lasts-until",
            Self::NoteEnd => "note-end",
            Self::MarkProved => "mark-proved",
            Self::End => "end",
            Self::IsGone => "is-gone",
            Self::Quotas => "quotas",
            Self::Reservations => "reservations",
            Self::Link => "link",
            Self::LinkRead => "link-read",
            Self::MayStillCome => "may-still-come",
            Self::Bill => "bill",
            Self::Balances => "balances",
            Self::Regions => "regions",
            Self::Prices => "prices",
        }
    }
}
