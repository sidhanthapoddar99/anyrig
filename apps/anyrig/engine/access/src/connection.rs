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
    Access, Limits, Login, Own, Way,
    keys::{CONFIG, KNOWN_HOSTS, NAME, SOCKET},
    link::no_answer,
    tools::{self, Done, SSH},
    way::GATE,
};

/// How long an unused connection stays open, in seconds.
const QUIET: &str = "300";
/// What `ssh` says about the open connection.
const LOG: &str = "connection.log";
/// What it says about the server in between, when somebody has to find out which of the two failed.
const GATE_LOG: &str = "gate.log";
/// How the message begins when the server in between failed. It says nothing about the one behind it.
pub(crate) const GATE_FAILS: &str = "The server in between fails.";
const LOCK: &str = "connection.lock";
/// Without this `ssh` does not say that a server closed the connection, or that it has no host key of the kind that
/// was confirmed. A command over the open connection stays quiet, because its errors are the command's.
pub(crate) const TELLS: [&str; 2] = ["-o", "LogLevel=INFO"];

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
        ssh_in(&self.folder, CONFIG, &self.limits)
    }

    /// Writes down the way to an own server, when config.toml or a confirmed host key says another one than
    /// before. The open connection goes the old way, so it is closed first. A change counts for the next command
    /// that way, and not only after five quiet minutes.
    pub(crate) async fn follow_config(&self) -> Result<(), Refusal> {
        let Way::Own(own) = &self.way else {
            return Ok(());
        };
        let new = [
            (CONFIG, own.config()?),
            (KNOWN_HOSTS, own.known_hosts(true)?),
        ];
        let is_same = || -> Result<bool, Refusal> {
            for (name, text) in &new {
                let old = files::read_private(&self.folder.join(name))?;
                if old.as_deref() != Some(text.as_bytes()) {
                    return Ok(false);
                }
            }
            Ok(true)
        };
        files::private_folder(&self.folder)?;
        if is_same()? {
            return Ok(());
        }
        let _lock = self.lock().await?;
        if is_same()? {
            return Ok(());
        }
        self.close().await;
        for (name, text) in &new {
            files::write_private(&self.folder.join(name), text.as_bytes())?;
        }
        Ok(())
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

    /// Makes sure that a connection is open. The programs do it one after another, so they share one. A link has
    /// none that could stay open: each call over it is one of its own.
    pub(crate) async fn connect(&self) -> Result<(), Refusal> {
        if matches!(self.way, Way::Link(_)) {
            return Ok(());
        }
        self.follow_config().await?;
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
        if let Way::Own(own) = &self.way {
            for one in std::iter::once(&**own).chain(own.via.as_deref()) {
                one.login.is_there(&one.name)?;
            }
        }
        // One that a killed ssh left would keep the new one from being shared.
        files::remove(&self.folder.join(SOCKET))?;
        files::write_private(&self.folder.join(LOG), b"")?;
        let mut command = self.ssh();
        command.args(TELLS).args(["-M", "-N", "-f", "-E", LOG]);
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
        let said = if said.trim().is_empty() { err } else { said };
        if let Way::Own(own) = &self.way
            && let Some(gate) = own.via.as_deref()
            && let Some(why) = gate_fails(gate, &self.folder, CONFIG, &self.limits).await?
        {
            return Err(why);
        }
        Err(self.why(&said))
    }

    /// What `ssh` wrote into its log.
    pub(crate) fn said(&self, log: impl AsRef<Path>) -> String {
        let bytes = fs::read(self.folder.join(log)).unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// The refusal for what `ssh` said. What a link said is another program's word, and has none of these meanings.
    pub(crate) fn why(&self, said: &str) -> Refusal {
        let server = &self.server;
        match &self.way {
            Way::Rented => {}
            Way::Own(own) => return why_own(own, said),
            Way::Link(_) => {
                let said = clean(said.trim());
                let said = if said.is_empty() {
                    "it gave no reason"
                } else {
                    &said
                };
                return no_answer(server, said);
            }
        }
        if is_another_key(said) {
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
        Refusal::new(
            Cause::NoConnection,
            format!(
                "ssh cannot reach server {server}: {}",
                last_line(said).unwrap_or("it gave no reason")
            ),
            "Look at this computer's network, then try again",
        )
    }

    /// The words for `ssh` that run this script on the server.
    pub(crate) fn remote(command: &mut Command, script: &str) {
        command.args([OsStr::new(NAME), OsStr::new(script)]);
    }
}

/// `ssh` with one config of this folder and nothing else.
pub(crate) fn ssh_in(folder: &Path, config: &str, limits: &Limits) -> Command {
    let mut command = Command::new(SSH);
    let connect = format!("ConnectTimeout={}", limits.connect.as_secs().max(1));
    command
        .current_dir(folder)
        .args(["-F", config, "-o", &connect]);
    command
}

/// Why the server in between does not answer. Nothing when it does, and then the one behind it failed.
pub(crate) async fn gate_fails(
    gate: &Own,
    folder: &Path,
    config: &str,
    limits: &Limits,
) -> Result<Option<Refusal>, Refusal> {
    let log = folder.join(GATE_LOG);
    files::write_private(&log, b"")?;
    let mut command = ssh_in(folder, config, limits);
    command.args(TELLS).args(["-E", GATE_LOG, GATE, "true"]);
    let done = tools::run(command, limits.connect * 2).await?;
    if done.is_good {
        return Ok(None);
    }
    let said = String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).into_owned();
    let said = if said.trim().is_empty() {
        done.err
    } else {
        said
    };
    let mut why = why_own(gate, &said);
    why.message = format!("{GATE_FAILS} {}", why.message);
    Ok(Some(why))
}

/// The last thing that `ssh` said, without its frame of signs.
fn last_line(said: &str) -> Option<&str> {
    let lines = said.lines().rev().map(str::trim);
    let mut lines = lines.filter(|line| !line.is_empty() && !line.starts_with('@'));
    lines.next().map(|line| line.trim_end_matches('.'))
}

fn is_another_key(said: &str) -> bool {
    let words = [
        "Host key verification failed",
        "HOST IDENTIFICATION HAS CHANGED",
        "no matching host key type",
    ];
    words.iter().any(|words| said.contains(words))
}

/// The refusal for what `ssh` said about one of the person's own servers. Nothing here speaks of ending it.
pub(crate) fn why_own(own: &Own, said: &str) -> Refusal {
    let (called, name) = (own.called(), clean(&own.name));
    if is_another_key(said) {
        let confirmed = own.known.as_ref().map_or("none", |its| &its.fingerprint);
        let shown = said
            .split_whitespace()
            .find(|word| word.starts_with("SHA256:"))
            .map(|word| clean(word.trim_end_matches('.')));
        let shown = shown.unwrap_or_else(|| "a key of another kind".to_owned());
        return Refusal::new(
            Cause::HostKey,
            format!(
                "What answers at the address of {called} shows another host key than the one that was confirmed. \
                 Nothing was sent to it. Confirmed: {confirmed}. Shown now: {shown}"
            ),
            format!(
                "Find out why, such as a new system on it. When you know that it is right, confirm the new \
                 key: anyrig server confirm {name}"
            ),
        );
    }
    if said.contains("Permission denied") {
        let place = own.place();
        let fix = match &own.login {
            Login::Key(path) => format!(
                "Let the server take it, from a terminal: ssh-copy-id -i {}.pub -p {} {place}",
                clean(&path.to_string_lossy()),
                own.address.port
            ),
            Login::Agent => format!(
                "Add a key to your agent that {place} takes, or name one under [servers.{name}] in \
                 config.toml: key = \"<path>\""
            ),
        };
        return Refusal::new(
            Cause::NoConnection,
            format!(
                "{called} refused the login: it does not take {}",
                own.login.called()
            ),
            fix,
        );
    }
    let (what, fix) = match (last_line(said), &own.tunnel) {
        (Some(line), None) => (
            clean(line),
            "Look whether the server is on, and at this computer's network. Then try again"
                .to_owned(),
        ),
        (Some(line), Some(tunnel)) => (
            format!("{} (through {tunnel})", clean(line)),
            format!(
                "Look whether the server is on. {tunnel} may need a sign-in first: {tunnel} access login {}",
                own.address.host
            ),
        ),
        (None, _) => (
            "the connection ended without a reason. The user there may have no shell".to_owned(),
            format!(
                "Try it by hand: ssh -p {} {}",
                own.address.port,
                own.place()
            ),
        ),
    };
    Refusal::new(
        Cause::NoConnection,
        format!("ssh cannot work on {called}: {what}"),
        fix,
    )
}
