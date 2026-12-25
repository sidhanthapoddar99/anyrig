//! The way to one of the person's own servers: where it answers, whose login opens it, which host key is its own,
//! and what `ssh` gets to read about that. A rented server has a key of anyrig's own instead, and
//! [`crate::keys`] writes its config.
//!
//! anyrig never opens the person's key. It writes down its path, and `ssh` alone reads the file.

use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

use anyrig_provider_contract::Address;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    own::{ALGORITHMS, algorithms_of, is_plain},
    words::clean,
};

use crate::{
    keys::{KNOWN_HOSTS, NAME, SOCKET},
    tools,
};

/// The name of the server in between, in the config of the one behind it.
pub(crate) const GATE: &str = "gate";

/// How to reach one own server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    /// What the person calls it.
    pub name: String,
    /// The ID of its record. `ssh` keeps its host key under this name, wherever it answers.
    pub alias: RecordId,
    pub address: Address,
    pub login: Login,
    /// The host key that a person confirmed. Without one only a first look goes there.
    pub known: Option<Known>,
    /// The server through which it is reached. That one has none itself.
    pub via: Option<Box<Own>>,
    /// The program that leads to it, by its name.
    pub tunnel: Option<String>,
}

/// Whose login opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Login {
    /// The private key in this file.
    Key(PathBuf),
    /// Whatever the person's ssh agent holds.
    Agent,
}

/// A host key, and the same as people compare it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    /// Such as `ssh-ed25519 AAAA…`.
    pub key: String,
    /// Such as `SHA256:…`.
    pub fingerprint: String,
}

/// Whether a file goes to `ssh` for work, or for the first look at a host key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For<'f> {
    Work,
    /// The first look learns the key into this file and offers nothing of the person.
    FirstLook(&'f str),
}

impl Own {
    /// Its name with its ID, for a sentence.
    pub fn called(&self) -> String {
        format!("{} ({})", clean(&self.name), self.alias)
    }

    /// Such as `sid@homelab`.
    pub(crate) fn place(&self) -> String {
        format!("{}@{}", self.address.user, self.address.host)
    }

    fn known(&self) -> Result<&Known, Refusal> {
        self.known.as_ref().ok_or_else(|| not_confirmed(&self.name))
    }

    /// Everything that `ssh` goes by for work on this server.
    pub(crate) fn config(&self) -> Result<String, Refusal> {
        self.text(For::Work)
    }

    /// The config for the first look, which keeps the host key that it sees in the file `into`.
    pub(crate) fn look_config(&self, into: &str) -> Result<String, Refusal> {
        self.text(For::FirstLook(into))
    }

    /// The confirmed host keys of this server and of the one in between, a line for each.
    pub(crate) fn known_hosts(&self, with_its_own: bool) -> Result<String, Refusal> {
        let mut text = String::new();
        let its_own = with_its_own.then_some(self);
        for one in its_own.into_iter().chain(self.via.as_deref()) {
            let _ = writeln!(text, "{} {}", one.alias, one.known()?.key);
        }
        Ok(text)
    }

    fn text(&self, what: For<'_>) -> Result<String, Refusal> {
        let mut text = format!(
            "# anyrig wrote this for your own server {}, and writes it again at each change.\n",
            self.alias
        );
        text += &self.block(NAME, what)?;
        if self.via.is_some() {
            let _ = writeln!(text, "  ProxyJump {GATE}");
        }
        if let Some(tunnel) = &self.tunnel {
            let _ = writeln!(text, "  ProxyCommand {}", tunnel_command(tunnel)?);
        }
        if let Some(via) = &self.via {
            // ssh gives nothing of the first block to the second, so every line that keeps it strict stands
            // here again.
            text.push('\n');
            text += &via.block(GATE, For::Work)?;
        }
        Ok(text)
    }

    /// The lines for one host.
    fn block(&self, name: &str, what: For<'_>) -> Result<String, Refusal> {
        let Address { host, port, user } = &self.address;
        // The config was checked when it was read. This is the last place before it becomes a file of ssh.
        if !is_plain(host, ".:-_") || !is_plain(user, ".-_") || *port == 0 {
            return Err(Refusal::new(
                Cause::Config,
                format!(
                    "The address of your own server {} cannot be used: {user:?} at {host:?}, port {port}",
                    clean(&self.name)
                ),
                "Correct it in config.toml: ssh = \"user@host:port\"",
            ));
        }
        let mut text = format!(
            "Host {name}\n  HostName {host}\n  Port {port}\n  User {user}\n\n  HostKeyAlias {}\n",
            self.alias
        );
        match what {
            For::Work => {
                let known = self.known()?;
                let algorithms = algorithms_of(&known.key)
                    .ok_or_else(|| Refusal::internal("a confirmed host key is no key"))?;
                let _ = write!(
                    text,
                    "  # Only the host key that a person confirmed is right, wherever the server answers.
  HostKeyAlgorithms {algorithms}
  StrictHostKeyChecking yes
  UserKnownHostsFile {KNOWN_HOSTS}
"
                );
                text += &self.login.lines()?;
            }
            For::FirstLook(into) => {
                // `none` would also take the agent from the ssh that logs in to the server in between. Without a
                // login by key this one never asks it.
                let agent = self.via.as_ref().map_or("none", |_| "SSH_AUTH_SOCK");
                let _ = write!(
                    text,
                    "  # A first look: it learns the host key into a file of its own, for a person to compare.
  HostKeyAlgorithms {ALGORITHMS}
  StrictHostKeyChecking accept-new
  UserKnownHostsFile {into}
  HashKnownHosts no

  # Nothing of the person is offered to somebody whom nobody has confirmed.
  IdentityFile none
  IdentityAgent {agent}
  PubkeyAuthentication no
  PasswordAuthentication no
  KbdInteractiveAuthentication no
  HostbasedAuthentication no
"
                );
            }
        }
        // Only the server itself shares a connection. The way through another one belongs to that connection.
        let socket = if name == NAME && what == For::Work {
            SOCKET
        } else {
            "none"
        };
        let _ = write!(
            text,
            "  GlobalKnownHostsFile /dev/null
  UpdateHostKeys no
  BatchMode yes

  # Nothing of this computer is lent to it.
  ForwardAgent no
  ForwardX11 no
  ClearAllForwardings yes

  # A silent connection is given up after a minute.
  ControlPath {socket}
  ServerAliveInterval 15
  ServerAliveCountMax 4
  LogLevel ERROR
"
        );
        Ok(text)
    }
}

impl Login {
    fn lines(&self) -> Result<String, Refusal> {
        let its = match self {
            Self::Key(path) => format!(
                "  # Only this key, from its file or from the agent that holds it. No other key is offered.
  IdentityFile {}
  IdentitiesOnly yes
",
                quoted(path)?
            ),
            Self::Agent => {
                "  # No key is named, so only the agent is asked and no file is tried.\n  IdentityFile none\n"
                    .to_owned()
            }
        };
        Ok(format!(
            "\n{its}  IdentityAgent SSH_AUTH_SOCK\n  PreferredAuthentications publickey\n"
        ))
    }

    /// What was tried, for a sentence.
    pub(crate) fn called(&self) -> String {
        match self {
            Self::Key(path) => format!("the key {}", clean(&path.to_string_lossy())),
            Self::Agent => "any key of your ssh agent".to_owned(),
        }
    }

    /// Whether there is something to log in with. It looks only whether the file is there, and never into it.
    pub(crate) fn is_there(&self, name: &str) -> Result<(), Refusal> {
        let name = clean(name);
        let refused = |what: String, fix: String| Err(Refusal::new(Cause::NoConnection, what, fix));
        match self {
            Self::Key(path) if !path.exists() => refused(
                format!(
                    "The key that config.toml names for {name} is not there: {}",
                    clean(&path.to_string_lossy())
                ),
                format!("Correct `key` under [servers.{name}]"),
            ),
            Self::Agent if std::env::var_os("SSH_AUTH_SOCK").is_none_or(|its| its.is_empty()) => {
                refused(
                    format!(
                        "config.toml names no key for {name}, and no ssh agent runs here, so there is nothing \
                         to log in with"
                    ),
                    format!(
                        "Add the path of your key under [servers.{name}], such as key = \
                         \"~/.ssh/id_ed25519\". Or start an agent"
                    ),
                )
            }
            _ => Ok(()),
        }
    }
}

/// A path as one word of an ssh config. ssh reads `%` in it as the beginning of a token.
fn quoted(path: &Path) -> Result<String, Refusal> {
    let is_odd = |c: char| c.is_control() || matches!(c, '"' | '\'' | '$' | '\\');
    match path.to_str() {
        Some(text) if path.is_absolute() && !text.contains(is_odd) => {
            Ok(format!("\"{}\"", text.replace('%', "%%")))
        }
        _ => Err(Refusal::new(
            Cause::Config,
            "The path of a login key cannot be given to ssh: it has to be whole, without a quote, a $ or a \
             backslash",
            "Correct `key` in config.toml",
        )),
    }
}

/// The line that leads through a tunnel. The person's shell runs it, so nothing free stands in it.
fn tunnel_command(tunnel: &str) -> Result<String, Refusal> {
    let program = tools::find(tunnel).ok_or_else(|| {
        Refusal::new(
            Cause::NoConnection,
            format!("The server is reached through {tunnel}, and this computer has no {tunnel}"),
            format!("Install {tunnel}, or remove `tunnel` from the server in config.toml"),
        )
    })?;
    let text = program.to_str().filter(|text| {
        program.is_absolute() && !text.contains(|c: char| c.is_control() || "\"'`$\\%!".contains(c))
    });
    let text = text.ok_or_else(|| {
        Refusal::new(
            Cause::NoConnection,
            format!(
                "The path of {tunnel} cannot be given to ssh: {}",
                clean(&program.to_string_lossy())
            ),
            "Install it in a folder with a plain name",
        )
    })?;
    Ok(format!("\"{text}\" access ssh --hostname %h"))
}

/// The refusal for a server whose host key nobody has confirmed.
pub fn not_confirmed(name: &str) -> Refusal {
    let name = clean(name);
    Refusal::new(
        Cause::NotConfirmed,
        format!(
            "Nobody has confirmed the host key of your own server {name} yet, so nothing is sent to it"
        ),
        format!("Look at it and confirm it: anyrig server confirm {name}"),
    )
}

#[cfg(test)]
mod tests;
