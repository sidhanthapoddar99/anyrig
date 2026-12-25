//! Work on a machine that no ssh reaches, through the provider's own connection, such as a Colab session.
//!
//! A link carries code and files and decides nothing. What comes from there is hostile until the engine has
//! checked it.

use std::{ops::Range, path::PathBuf};

use async_trait::async_trait;
use jiff::SignedDuration;

use crate::Failure;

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
    /// The provider names the address for exactly this ID over TLS, and the machine carries the mark of its
    /// record.
    ByProvider,
}

/// What a provider lets one account do, beyond its quotas. The engine counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub at_once: Option<u32>,
    pub starts_an_hour: Option<u32>,
    pub starts_a_day: Option<u32>,
    pub longest: Option<SignedDuration>,
}

/// The provider's own sign-in, to be run at a person's terminal. The login stays with that program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}
