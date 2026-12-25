//! Why somebody calls a provider.
//!
//! One and the same request of a provider can be a look for a screen or a part of an end, and the code that sends
//! it does not know which. So whoever knows says it around the whole work, and everything inside hears it.

use tokio::task::futures::TaskLocalFuture;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Somebody wants to see something. It can wait.
    Look,
    /// Something is started or changed.
    Change,
    /// A server is ended, or its end is proved. It never waits.
    End,
}

impl Purpose {
    /// The part of anyrig's own share that a call for this leaves to those that matter more, in quarters.
    pub(super) const fn leaves(self) -> i64 {
        match self {
            Self::Look => 2,
            Self::Change => 1,
            Self::End => 0,
        }
    }
}

tokio::task_local! {
    static PURPOSE: Purpose;
}

/// Does this work, and every call in it is made for `purpose`. The innermost one counts.
pub fn with<F: Future>(purpose: Purpose, work: F) -> TaskLocalFuture<Purpose, F> {
    PURPOSE.scope(purpose, work)
}

/// Why the calls here are made. Where nobody said it, they count as those of an end and wait for nothing: to hold
/// up an end by mistake can cost money, and a look too many costs one refused call.
pub fn purpose() -> Purpose {
    PURPOSE.try_with(|purpose| *purpose).unwrap_or(Purpose::End)
}
