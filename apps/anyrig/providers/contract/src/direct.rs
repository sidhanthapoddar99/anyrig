//! Work on a machine that no ssh reaches, through the provider's own connection, such as a Colab session.

use async_trait::async_trait;

use crate::Failure;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    Standard,
    Error,
}

/// Takes the output in the order in which it came.
pub trait Sink: Send {
    fn take(&mut self, from: Out, bytes: &[u8]) -> std::io::Result<()>;
}

/// One entry of a folder there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_folder: bool,
    pub bytes: Option<u64>,
}

/// What comes from there is hostile until the engine has checked it.
#[async_trait]
pub trait Direct: Send + Sync {
    /// Runs one line of the shell and gives its exit code. A connection that breaks is a [`Failure`] and never
    /// an exit code, because the command may still run.
    async fn run(&self, id: &str, line: &str, sink: &mut dyn Sink) -> Result<i32, Failure>;
    /// Whole or not at all.
    async fn write(&self, id: &str, path: &str, bytes: &[u8]) -> Result<(), Failure>;
    /// No more than `most` bytes, and a refusal when there are more.
    async fn read(&self, id: &str, path: &str, most: u64) -> Result<Vec<u8>, Failure>;
    async fn list(&self, id: &str, path: &str) -> Result<Vec<Entry>, Failure>;
}
