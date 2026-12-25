//! What can go wrong at a provider, sorted by what the caller may conclude from it.

use std::fmt;

use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
};

/// Each kind allows another conclusion, so a provider never folds two of them into one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FailureKind {
    /// The request was sent and no clear answer came back. It may have happened.
    NoAnswer,
    /// The request never left this computer, or the provider could not be reached at all.
    Unreachable,
    RateLimited,
    NoCapacity,
    QuotaFull,
    NoLogin,
    LoginExpired,
    NotAllowed,
    WrongRegion,
    /// The account lacks something that a person has to set up there first.
    NotSetUp,
    Unsupported,
}

impl FailureKind {
    pub const ALL: [Self; 11] = [
        Self::NoAnswer,
        Self::Unreachable,
        Self::RateLimited,
        Self::NoCapacity,
        Self::QuotaFull,
        Self::NoLogin,
        Self::LoginExpired,
        Self::NotAllowed,
        Self::WrongRegion,
        Self::NotSetUp,
        Self::Unsupported,
    ];

    const fn cause_and_fix(self) -> (Cause, &'static str) {
        match self {
            Self::NoAnswer => (
                Cause::CannotTell,
                "Try again. Until the provider answers, count it as running",
            ),
            Self::Unreachable => (
                Cause::Unreachable,
                "Check this computer's network, then try again",
            ),
            Self::RateLimited => (Cause::RateLimited, "Wait a minute, then try again"),
            Self::NoCapacity => (
                Cause::NoCapacity,
                "Try another type or region, or try again later",
            ),
            Self::QuotaFull => (
                Cause::QuotaFull,
                "Ask the provider for a higher quota, or end another server",
            ),
            Self::NoLogin => (Cause::NoLogin, "Log in with the provider's own tool"),
            Self::LoginExpired => (
                Cause::LoginExpired,
                "Log in again with the provider's own tool",
            ),
            Self::NotAllowed => (
                Cause::NotAllowed,
                "Give the account that right at the provider",
            ),
            Self::WrongRegion => (Cause::WrongRegion, "Choose a region that has that type"),
            Self::NotSetUp => (Cause::NotSetUp, "Set it up at the provider, then try again"),
            Self::Unsupported => (Cause::Unsupported, "Use a provider that can do that"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    /// The provider's name and what it said, without any login.
    pub message: String,
    /// What to do about it, when the provider knows better than the kind does, such as the exact command.
    pub fix: Option<String>,
    /// What a start has cost although it failed, because something ran until the provider ended it again. `None`
    /// when nothing ran.
    pub spent: Option<Usd>,
}

impl Failure {
    pub fn new(kind: FailureKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            fix: None,
            spent: None,
        }
    }

    #[must_use]
    pub fn with_fix(self, fix: impl Into<String>) -> Self {
        Self {
            fix: Some(fix.into()),
            ..self
        }
    }

    /// True when the provider may have done what was asked although it reported an error. After a start,
    /// that means a server may be running.
    pub fn may_have_happened(&self) -> bool {
        self.kind == FailureKind::NoAnswer
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        let (cause, fix) = failure.kind.cause_and_fix();
        let fix = failure.fix.unwrap_or_else(|| fix.to_owned());
        Self::new(cause, failure.message, fix)
    }
}
