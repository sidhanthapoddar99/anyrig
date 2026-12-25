//! The words for a command that did not end by itself, or whose end nobody saw. Each comes with what of it is true
//! also once the server is gone.

use std::{path::Path, time::Duration};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::{clean, span},
};
use jiff::{SignedDuration, Timestamp};

use super::Stopped;
use crate::Host;

impl Host<'_> {
    pub(super) fn late(
        &self,
        limit: Duration,
        stopped: &Stopped,
        run: &RecordId,
        folder: &Path,
    ) -> (Refusal, String) {
        let limit = SignedDuration::try_from(limit).map_or_else(|_| String::new(), span);
        let reached = format!(
            "The command on {} reached its limit of {limit}",
            clean(&self.record.name)
        );
        let why = match stopped {
            Stopped::AllGone => Refusal::new(
                Cause::Stopped,
                format!("{reached}, and the server ended it with everything it had started"),
                format!(
                    "Run it again with a longer --limit. What it had printed is in {}",
                    folder.display()
                ),
            ),
            Stopped::Left(what) => Refusal::new(
                Cause::Stopped,
                format!("{reached}, and something of it may still run: {what}"),
                self.look(run, folder),
            ),
        };
        (why, reached)
    }

    pub(super) fn stopped(
        &self,
        stopped: &Stopped,
        run: &RecordId,
        folder: &Path,
    ) -> (Refusal, String) {
        let name = clean(&self.record.name);
        let why = match stopped {
            Stopped::AllGone => Refusal::new(
                Cause::Stopped,
                format!(
                    "It was told to stop. The command on {name} was ended, with everything it had started"
                ),
                format!(
                    "Run it again when you need it. What it had printed is in {}",
                    folder.display()
                ),
            ),
            Stopped::Left(what) => Refusal::new(
                Cause::Stopped,
                format!("It was told to stop, and the command may still run on {name}: {what}"),
                self.look(run, folder),
            ),
        };
        (why, "It was told to stop".to_owned())
    }

    /// What a person does about a command that may still run.
    fn look(&self, run: &RecordId, folder: &Path) -> String {
        let look = if self.is_own() {
            format!(
                "See whether it still runs: anyrig server check {}. End it: anyrig stop {run}",
                clean(&self.record.name)
            )
        } else {
            format!("Look at it: anyrig exec {} -- ps -ef", self.record.id)
        };
        format!("{look}. What it had printed is in {}", folder.display())
    }

    pub(super) fn lost(
        &self,
        said: &str,
        now: Timestamp,
        run: &RecordId,
        folder: &Path,
    ) -> (Refusal, String) {
        let name = clean(&self.record.name);
        let end = self.record.server().and_then(|server| server.proved_end);
        if let Some(end) = end.filter(|end| *end <= now) {
            let past = span(now.duration_since(end));
            let happened = format!(
                "The connection to {name} broke while the command ran. The server was to end by itself {past} \
                 ago, and the command with it"
            );
            let why = Refusal::new(
                Cause::ConnectionLost,
                happened.clone(),
                format!(
                    "Give the next one more time: anyrig extend. What it had printed is in {}",
                    folder.display()
                ),
            );
            return (why, happened);
        }
        let last = said.lines().rev().find(|line| !line.trim().is_empty());
        let why = last.map_or_else(String::new, |line| format!(" ({})", clean(line.trim())));
        let happened = format!("The connection to {name} broke while the command ran{why}");
        let why = Refusal::new(
            Cause::ConnectionLost,
            format!("{happened}. Nobody can tell how it ends, and it may still run there"),
            self.look(run, folder),
        );
        (why, happened)
    }
}
