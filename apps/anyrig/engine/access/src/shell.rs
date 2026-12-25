//! A shell on the server, in the person's own terminal.

use std::{io::IsTerminal, time::Duration};

use anyrig_types::cause::{Cause, Refusal};
use tokio::time::sleep;

use crate::{
    Access, Host,
    copy::Stands,
    keys::NAME,
    link::no_shell,
    script,
    tools::{SSH, not_started},
};

/// How often the caller may look at the time. A computer that slept meanwhile is noticed that way too.
const LOOK: Duration = Duration::from_secs(1);

impl Host<'_> {
    /// Opens a shell in this folder, or in the home there, and gives the code that it ends with. `look` is
    /// called every second meanwhile.
    pub async fn shell(&self, stands: &Stands, mut look: impl FnMut()) -> Result<u8, Refusal> {
        self.end()?;
        let access = self.over_ssh(no_shell).await?;
        access.connect().await?;
        let mut command = access.ssh();
        let log = "shell.log";
        command.args(["-E", log]);
        let script = match stands {
            Stands::In(folder) => Some(script::shell_in(folder)),
            Stands::AtWork(folder) => Some(script::shell_at_work(folder)),
            Stands::InTheHome => None,
        };
        if let Some(script) = script {
            // Only a login without a command gets a terminal by itself.
            if std::io::stdin().is_terminal() {
                command.arg("-t");
            }
            Access::remote(&mut command, &script);
        } else {
            command.arg(NAME);
        }
        let mut child = command.spawn().map_err(|e| not_started(SSH, &e))?;
        let status = loop {
            tokio::select! {
                status = child.wait() => break status,
                () = sleep(LOOK) => look(),
            }
        };
        let code = status.ok().and_then(|status| status.code());
        match code.and_then(|code| u8::try_from(code).ok()) {
            // `ssh` ends with this one itself when the connection breaks. A shell can end with it too, and
            // then the connection is still there.
            Some(255) if !access.tell("check").await => {}
            Some(code) => return Ok(code),
            None => {}
        }
        let id = &self.record.id;
        Err(Refusal::new(
            Cause::ConnectionLost,
            format!("The connection to server {id} broke, and the shell on it is gone"),
            format!("Open another one: anyrig ssh {id}"),
        ))
    }
}
