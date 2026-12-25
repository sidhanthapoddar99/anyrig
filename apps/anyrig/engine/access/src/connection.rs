//! The one connection to a server. `ssh` itself keeps it open for every command and every program, and closes
//! it after some quiet minutes.

use std::{ffi::OsStr, fs, path::Path, process::Stdio};

use anyrig_base::{files, lock::Lock};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};
use tokio::process::Command;

use crate::{
    Access, Way,
    keys::{CONFIG, NAME, SOCKET},
    link::no_answer,
    tools::{self, Done, SSH},
};

/// How long an unused connection stays open, in seconds.
const QUIET: &str = "300";
/// What `ssh` says about the open connection.
const LOG: &str = "connection.log";
const LOCK: &str = "connection.lock";

impl Access {
    /// Opens a connection and runs a command that does nothing, so that both the login and the server's own
    /// key are known to be right.
    pub async fn answers(&self) -> Result<(), Refusal> {
        self.connect().await?;
        let mut command = self.ssh();
        command.args(["-E", LOG, NAME, "true"]);
        let done = tools::run(command, self.limits.connect).await?;
        if done.is_good {
            return Ok(());
        }
        Err(self.why(&self.said(LOG)))
    }

    /// `ssh` with this server's config and nothing else. It works in the folder with the keys.
    pub(crate) fn ssh(&self) -> Command {
        let mut command = Command::new(SSH);
        let connect = format!("ConnectTimeout={}", self.limits.connect.as_secs().max(1));
        command
            .current_dir(&self.folder)
            .args(["-F", CONFIG, "-o", &connect]);
        command
    }

    /// The folder with the keys, once a start has written down where the server answers.
    fn is_known(&self) -> Result<(), Refusal> {
        let config = self.folder.join(CONFIG);
        if config.exists() {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::NoConnection,
            format!(
                "The key of server {} is not here any more, so nobody can log in: {} is missing",
                self.server,
                config.display()
            ),
            format!("End it and start another: anyrig down {}", self.server),
        ))
    }

    pub(crate) fn is_open(&self) -> bool {
        self.folder.join(SOCKET).exists()
    }

    /// Whether a connection is open and answers here. A socket alone may be what a killed `ssh` has left.
    pub async fn is_connected(&self) -> bool {
        self.is_open() && self.tell("check").await
    }

    /// Makes sure that a connection is open. The programs do it one after another, so they share one.
    pub(crate) async fn connect(&self) -> Result<(), Refusal> {
        self.is_known()?;
        let _lock = self.lock().await?;
        if self.is_connected().await {
            return Ok(());
        }
        self.open().await
    }

    /// Opens a new connection in the place of one that gives no answer. What still runs over the old one is
    /// left alone, because it may only be slow.
    pub(crate) async fn replace(&self) -> Result<(), Refusal> {
        let _lock = self.lock().await?;
        self.tell("stop").await;
        self.open().await
    }

    /// Ends the open connection, and with it everything that runs over it.
    pub(crate) async fn close(&self) {
        if self.is_open() {
            self.tell("exit").await;
        }
    }

    /// Whether the open connection has taken this word. That one is dead says nothing here.
    pub(crate) async fn tell(&self, word: &str) -> bool {
        let mut command = self.ssh();
        command.args(["-O", word, NAME]);
        let done = tools::run(command, self.limits.answer).await;
        done.is_ok_and(|done| done.is_good)
    }

    async fn lock(&self) -> Result<Lock, Refusal> {
        // The one before may be opening a connection, and looks for an old one before that.
        let most = self.limits.connect * 2 + self.limits.answer * 2;
        let lock = Lock::wait_for(&self.folder.join(LOCK), most).await?;
        lock.ok_or_else(|| {
            Refusal::new(
                Cause::Busy,
                "Another anyrig is opening a connection to this server and does not finish",
                "Try again in a minute",
            )
        })
    }

    async fn open(&self) -> Result<(), Refusal> {
        // One that a killed ssh left would keep the new one from being shared.
        files::remove(&self.folder.join(SOCKET))?;
        files::write_private(&self.folder.join(LOG), b"")?;
        let mut command = self.ssh();
        command.args(["-M", "-N", "-f", "-E", LOG]);
        command.args(["-o", &format!("ControlPersist={QUIET}"), NAME]);
        // It goes on in the background with whatever it holds, and nobody here would wait for that.
        command.stdout(Stdio::null()).stderr(Stdio::null());
        // The handshake has its own limit. Looking up a name comes before that.
        let done = tools::run_as_it_is(command, self.limits.connect * 2).await?;
        if done.is_good {
            return Ok(());
        }
        let Done { err, .. } = done;
        let said = self.said(LOG);
        Err(self.why(if said.trim().is_empty() { &err } else { &said }))
    }

    /// What `ssh` wrote into its log.
    pub(crate) fn said(&self, log: impl AsRef<Path>) -> String {
        let bytes = fs::read(self.folder.join(log)).unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// The refusal for what `ssh` said. What a link said is another program's word, and has none of these meanings.
    pub(crate) fn why(&self, said: &str) -> Refusal {
        let server = &self.server;
        if matches!(self.way, Way::Link(_)) {
            let said = clean(said.trim());
            let said = if said.is_empty() {
                "it gave no reason"
            } else {
                &said
            };
            return no_answer(server, said);
        }
        let another_key = [
            "Host key verification failed",
            "HOST IDENTIFICATION HAS CHANGED",
            "no matching host key type",
        ];
        if another_key.iter().any(|words| said.contains(words)) {
            return Refusal::new(
                Cause::HostKey,
                format!(
                    "What answers at the address of server {server} is not that server: it shows another host \
                     key than the one it was started with. Nothing was sent to it"
                ),
                format!(
                    "Send nothing there. End the server, and look at it in the provider's own console: anyrig \
                     down {server}"
                ),
            );
        }
        if said.contains("Permission denied") {
            return Refusal::new(
                Cause::NoConnection,
                format!("Server {server} does not take the key that it was started with"),
                format!("End it and start another: anyrig down {server}"),
            );
        }
        let last = said.lines().rev().map(str::trim);
        let last = last
            .filter(|line| !line.is_empty())
            .find(|line| !line.starts_with('@'));
        Refusal::new(
            Cause::NoConnection,
            format!(
                "ssh cannot reach server {server}: {}",
                last.unwrap_or("it gave no reason").trim_end_matches('.')
            ),
            "Look at this computer's network, then try again",
        )
    }

    /// The words for `ssh` that run this script on the server.
    pub(crate) fn remote(command: &mut Command, script: &str) {
        command.args([OsStr::new(NAME), OsStr::new(script)]);
    }
}
