//! What can go wrong at the fake cloud when a test asks for it.

use anyrig_provider_contract::{Failure, FailureKind};
use serde::{Deserialize, Serialize};

/// The calls that can run into trouble.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Operation {
    Account,
    Offers,
    /// The try of a start that starts nothing.
    MayStart,
    /// The list of everything on the account.
    Everything,
    Start,
    Find,
    Look,
    /// Several servers in one question.
    LookMany,
    Address,
    ProveEnd,
    MoveEnd,
    LastsUntil,
    NoteEnd,
    MarkProved,
    End,
    IsGone,
    WhyGone,
    Quotas,
    Reservations,
    /// Every call over the link to a machine without ssh, and the opening of that link.
    Link,
    /// A read of a file over that link.
    LinkRead,
    /// The question whether a start can still bring a server.
    MayStillCome,
    /// The making of a bucket, a snapshot or an image.
    Keep,
    /// The list of them, or of the files in a bucket.
    LookKept,
    DeleteKept,
    KeptIsGone,
    KeptPrice,
    IsPrivate,
    DeleteObject,
    DeleteAfter,
    /// The addresses that open a file, and copies in pieces.
    FileLink,
    Registry,
    Bill,
    Balances,
    Regions,
    /// The past of a Spot price.
    Prices,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trouble {
    /// It happens, and the answer is lost.
    LostAnswer,
    /// A start happens, its answer is lost, and nobody can see the server for this many minutes.
    ShowsUpLate {
        minutes: u32,
    },
    /// A start happens without the timer that ends the server.
    NoTimer,
    /// A start happens, and in the script of its first boot the call after this many fails.
    BootFails {
        calls: u32,
    },
    /// A start happens, and its first boot stops for good after this many calls.
    BootDies {
        calls: u32,
    },
    /// A start happens, and the server answers ssh with a host key that nobody gave it.
    AnotherHostKey,
    /// A start happens, and the server takes every connection and never says a word.
    Silent,
    /// A start happens, and the server never gets an address.
    NoAddress,
    /// A start happens, the server runs for this many minutes, and the provider takes it back and says so.
    TakenBack {
        minutes: u32,
    },
    /// A bucket is made, and everybody can read it.
    OpenToAll,
    /// A snapshot or an image is made, and the provider works on it for this many minutes.
    ReadyLate {
        minutes: u32,
    },
    /// A snapshot or an image is made, and the provider gives up on it. It never gets ready, and it bills.
    GivesUp,
    /// The price list does not name what is asked for.
    NoPrice,
    /// The price list names a price of nothing.
    FreeOfCharge,
    /// The address opens nothing any more when it is used.
    RunsOut,
    /// Another file of the same size comes in over the address than the one that was announced.
    AnotherFile,
    /// An end is accepted and never finishes, until the test says so.
    Hangs,
    /// The provider takes the question and never says a word.
    NeverAnswers,
    /// The provider says no, and nothing happens.
    TooManyRequests,
    QuotaFull,
    NoCapacity,
    LoginExpired,
    NoLogin,
    NotAllowed,
    /// The network is down, and nothing happens.
    Offline,
    /// The bill holds only what ran until two days ago.
    CountsLate,
    /// The bill does not show the tags of anyrig.
    TagsOff,
    /// The bill shows the tag of the servers and not the one of what is kept.
    KeptTagOff,
    /// One page of the bill does not come, so all of it is worth nothing.
    LosesAPage,
    /// The bill has an amount that is no number.
    BrokenAmount,
}

impl Trouble {
    /// The error of a call that did nothing.
    pub(crate) fn refusal(self) -> Option<Failure> {
        let (kind, message) = match self {
            Self::LostAnswer
            | Self::ShowsUpLate { .. }
            | Self::NoTimer
            | Self::BootFails { .. }
            | Self::BootDies { .. }
            | Self::AnotherHostKey
            | Self::Silent
            | Self::NoAddress
            | Self::TakenBack { .. }
            | Self::OpenToAll
            | Self::ReadyLate { .. }
            | Self::GivesUp
            | Self::NoPrice
            | Self::FreeOfCharge
            | Self::RunsOut
            | Self::AnotherFile
            | Self::Hangs
            | Self::CountsLate
            | Self::TagsOff
            | Self::KeptTagOff
            | Self::NeverAnswers => {
                return None;
            }
            Self::TooManyRequests => (FailureKind::RateLimited, "fake: too many requests"),
            Self::QuotaFull => (FailureKind::QuotaFull, "fake: the quota is full"),
            Self::NoCapacity => (
                FailureKind::NoCapacity,
                "fake: no server of that type is free",
            ),
            Self::LoginExpired => (FailureKind::LoginExpired, "fake: the login has expired"),
            Self::NoLogin => (FailureKind::NoLogin, "fake: there is no login"),
            Self::NotAllowed => (FailureKind::NotAllowed, "fake: the account may not do that"),
            Self::LosesAPage => (
                FailureKind::NoAnswer,
                "fake: a page of the bill did not come",
            ),
            Self::BrokenAmount => (
                FailureKind::NoAnswer,
                "fake: the bill has an amount that is no number",
            ),
            Self::Offline => (
                FailureKind::Unreachable,
                "fake: the provider cannot be reached",
            ),
        };
        Some(Failure::new(kind, message))
    }

    pub(crate) fn loses_answer(self) -> bool {
        matches!(self, Self::LostAnswer | Self::ShowsUpLate { .. })
    }
}

pub(crate) fn lost_answer() -> Failure {
    Failure::new(
        FailureKind::NoAnswer,
        "fake: the connection broke before the answer",
    )
}
