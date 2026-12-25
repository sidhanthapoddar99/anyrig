//! Work on a machine that no ssh reaches, through the provider's own connection, such as a Colab session.
//!
//! A link carries code and files and decides nothing. What comes from there is hostile until the engine has
//! checked it.

use std::{ops::Range, path::PathBuf};

use anyrig_types::id::RecordId;
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{Failure, FailureKind};

/// Where anyrig keeps its files on such a machine, in the folder in which the code of a link begins.
pub const FOLDER: &str = ".anyrig";
/// Where the files lie that the engine sends with [`Link::put`] and reads with [`Link::read`]. It stands beside
/// [`FOLDER`], because the server that hands files over on such a machine may refuse every name that begins with a dot.
pub const INBOX: &str = "anyrig-inbox";
/// The file in [`FOLDER`] that holds the [`Mark`], as JSON.
pub const MARK: &str = "server";

/// Whose a machine is, where its provider keeps no tags. The engine writes it as the first thing on a new
/// machine, and once more when the end is proved. A provider may read it and never writes it.
///
/// Everybody on the machine can change it, so it never proves alone that a machine is ours. It can only show
/// that a machine belongs to another record, and then nobody here touches it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub server: RecordId,
    pub project: Option<String>,
    /// When the start was asked for, because the provider may give no time.
    pub asked_at: Timestamp,
    /// The end that the start planned. An extension does not change it.
    pub planned_end: Timestamp,
    /// True until the end is proved.
    pub pending: bool,
}

/// How one run of code ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The code raised an error that nobody caught.
    Raised {
        name: String,
        text: String,
    },
    /// The interpreter is gone, so nobody knows how far the code came.
    Died,
}

/// Which part of a file a [`Link::put`] carries. A file counts only with its last part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Whole,
    First,
    /// The first of these has the number 2.
    Next(u32),
    Last,
}

/// Each path is a whole one. The engine asks the code for the folder in which it begins, and all paths lie in
/// [`INBOX`] there. What lies in [`FOLDER`] only code writes and reads. Several calls may run at once on one link.
#[async_trait]
pub trait Link: Send + Sync {
    /// Runs Python in an interpreter of its own and hands over what it prints, as it comes. A connection that
    /// breaks is a [`Failure`], because the code may still run.
    ///
    /// The lifetime of `out` is written out, because `async_trait` would otherwise tie each piece to the call.
    async fn code(
        &self,
        code: &str,
        out: &mut (dyn for<'a> FnMut(&'a [u8]) + Send),
    ) -> Result<Outcome, Failure>;

    /// Stops the code that this link runs.
    async fn interrupt(&self) -> Result<(), Failure>;

    async fn put(&self, path: &str, part: Part, bytes: &[u8]) -> Result<(), Failure>;

    /// `None` when there is no such file.
    async fn size(&self, path: &str) -> Result<Option<u64>, Failure>;

    /// The raw bytes of `range`, fewer at the end of the file, and a failure when more come.
    async fn read(&self, path: &str, range: Range<u64>) -> Result<Vec<u8>, Failure>;

    async fn remove(&self, path: &str) -> Result<(), Failure>;
}

/// How anyrig knows that it reaches the right machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Identity {
    /// By the ssh host key that the start gave it.
    HostKey,
    /// The provider names the address for exactly this ID over TLS, and the machine carries the [`Mark`] of its
    /// record.
    ///
    /// Such a provider makes the ID of a machine out of the record's ID and out of nothing else. It gives
    /// [`crate::Machine::tag`] only where the machine's ID is exactly the one that this record gives, and never by
    /// a name or a label that somebody could copy. [`crate::Machine::pending`] is true where it cannot tell.
    ByProvider,
}

/// What a provider lets one account do, beyond its quotas. The engine counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub at_once: Option<u32>,
    pub starts_an_hour: Option<u32>,
    pub starts_a_day: Option<u32>,
    /// How long one server may run in all, however often its end moves. How far ahead of now an end may lie is for
    /// [`crate::Ends`] to say.
    pub longest: Option<SignedDuration>,
}

/// A sign that the provider may have blocked the account. While one stands no start is asked for, and only a person who
/// has looked at the account lifts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    /// When the first sign came. `None` when nobody can read that any more.
    pub since: Option<Timestamp>,
    /// The provider's own words.
    pub why: String,
    /// Where a person looks, and at what.
    pub look: String,
    /// Which sign this is, so that one that came after it is not lifted with it.
    pub mark: String,
}

impl Blocked {
    /// The refusal of every start while this sign stands. `provider` is what the program calls it, and `account` is a
    /// name that `anyrig unblock` knows.
    pub fn refusal(&self, provider: &str, account: &str) -> Failure {
        let since = self.since.map_or_else(String::new, |since| {
            format!(" since {}", since.strftime("%Y-%m-%d %H:%M UTC"))
        });
        let why = format!(
            "This account may be blocked at {provider}, so anyrig starts nothing there{since}. {}",
            self.why
        );
        Failure::new(FailureKind::NotAllowed, why).with_fix(way_out(&self.look, account))
    }
}

/// What a person does after a sign of a block: where they look, and what they type then.
pub fn way_out(look: &str, account: &str) -> String {
    format!(
        "{}. Only when all is well there, let anyrig start something again: anyrig unblock {account}",
        look.trim_end_matches('.')
    )
}

/// The provider's own sign-in, to be run at a person's terminal. The login stays with that program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}
