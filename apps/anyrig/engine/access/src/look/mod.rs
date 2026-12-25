//! One look at a server that is in use: how busy it is and what is in use there. It is a short script over the
//! server's own connection, and nothing is installed there.

mod read;

use anyrig_types::{
    cause::{Cause, Refusal},
    look::Look,
};
use jiff::Timestamp;

use crate::Access;

const SCRIPT: &str = include_str!("look.sh");

/// What a server answered to a look. Nothing of it is believed before it is read.
#[derive(Debug)]
pub struct Load(Vec<u8>);

impl Access {
    /// Reads the server's counters once. It checks nothing about the server itself, so whoever calls it has to
    /// know that its end is proved.
    pub async fn load(&self) -> Result<Load, Refusal> {
        // One byte more than it may have, so that an answer that is too long is still told from a whole one.
        let said = self.step_up_to(read::MOST + 1, SCRIPT).await?;
        Ok(Load(said.out))
    }
}

impl Load {
    /// The look at this moment, which is when the answer came.
    pub fn read(&self, at: Timestamp) -> Result<Look, Refusal> {
        read::look(&self.0, at).map_err(|why| {
            Refusal::new(
                Cause::NoConnection,
                format!("What the server says about its load cannot be read: {why}"),
                "Look again. If it stays, report it",
            )
        })
    }
}
