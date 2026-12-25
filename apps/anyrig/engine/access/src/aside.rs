//! A question of anyrig's own to a server that is in use, such as how far a task is. It leaves no record of a
//! run, because a list of every look would hide what a person did.

use std::io::Cursor;

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

use crate::{Host, copy::Stands, run::Stopped, script, step::Kept};

/// The most that such a script may say here. A longer output is cut on the server.
const MOST: usize = 8 * 1024 * 1024;

/// A text as one word for the shell on the server.
pub fn quoted(text: &str) -> String {
    script::word(text)
}

impl Host<'_> {
    /// Runs a script in the plain shell of the server and gives what it printed. `input` reaches the script on
    /// its standard input, so a secret in it stands in no list of processes. A broken connection is a refusal,
    /// and then nobody can tell how far the script came.
    pub async fn aside(&self, body: &str, input: Option<Vec<u8>>) -> Result<String, Refusal> {
        self.end()?;
        let access = self.access();
        let mut session = access.begin_step(body).await?;
        let (out, err) = (Kept::new(MOST), Kept::errors());
        let input = input.map(|bytes| Box::new(Cursor::new(bytes)) as Box<_>);
        session.go(input, out.sink(), err.sink());
        if !session.ends().await {
            return Err(access.why(&session.said()));
        }
        Ok(out.take_text())
    }

    /// Ends everything that carries this ID and that this process started, first as Ctrl+C does and in the end
    /// for good. It refuses when something of it is left, or when nobody can tell.
    pub async fn end_unit(&self, process: u32, id: &RecordId) -> Result<(), Refusal> {
        self.end()?;
        match self.access().stop(process, id).await {
            Stopped::AllGone => Ok(()),
            Stopped::Left(what) => Err(Refusal::new(
                Cause::CannotTell,
                format!("The work on the server may still go on: {what}"),
                format!(
                    "Try again, or end the server: anyrig down {}",
                    self.record.id
                ),
            )),
        }
    }

    /// The folder of the last push, in which the work runs. Nothing when nothing was ever pushed there.
    pub async fn work_folder(&self) -> Result<Option<String>, Refusal> {
        Ok(match self.stands().await? {
            Stands::In(folder) => Some(folder),
            Stands::InTheHome => None,
        })
    }
}
