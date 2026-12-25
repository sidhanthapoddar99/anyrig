//! Work on a machine that no ssh reaches, over the provider's own connection to it.
//!
//! Everything else in this crate stays as it is: the same scripts run there, with the same marks, the same
//! records, the same limits and the same words. Only what `ssh` and `sshd` do elsewhere is done here: a small
//! program on the machine holds the three streams of a script, and this side fetches them.
//!
//! - What comes from there is hostile until it is checked, exactly as over ssh.
//! - Nothing on the machine is trusted because it was put there before. Each call brings its own code.
//! - A call that got no answer is never taken for one that did nothing.

mod call;
mod contact;
mod end;
mod run;

use std::{fmt, sync::Arc, time::Duration};

use anyrig_provider_contract::{Inside, link::Link};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

pub(crate) use self::{
    call::no_answer,
    end::{Found, no_end, started_again},
    run::Follower,
};

/// How long one question to the machine may take. The first one there can wait for half a minute, because the
/// interpreter of a new machine is slow to come.
const ANSWER: Duration = Duration::from_secs(90);
/// What more than one call needs.
const BOTH: &str = include_str!("both.py");

/// The open way to one machine.
pub(crate) struct Over {
    pub(crate) server: RecordId,
    pub(crate) link: Arc<dyn Link>,
    /// Where anyrig keeps its files there, as a whole path.
    pub(crate) folder: String,
    /// How the machine ends itself, in the provider's words.
    pub(crate) inside: Inside,
}

impl fmt::Debug for Over {
    /// Without the link, because it knows the machine's address and what opens it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Over")
            .field("server", &self.server)
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

/// The refusal for a shell and for every other program that needs ssh.
pub(crate) fn no_shell(server: &RecordId) -> Refusal {
    Refusal::new(
        Cause::Unsupported,
        format!("The provider of server {server} has no ssh that other programs may use"),
        format!("Run one command instead: anyrig exec {server} -- <command>"),
    )
}

/// The refusal for a port. A link carries commands and files, and nothing that stays open for another program.
pub(crate) fn no_port(server: &RecordId, port: u16) -> Refusal {
    Refusal::new(
        Cause::Unsupported,
        format!(
            "The provider of server {server} has no ssh, and its own connection carries no port to this computer"
        ),
        format!(
            "Ask the port on the server itself: anyrig exec {server} -- curl http://127.0.0.1:{port}"
        ),
    )
}
