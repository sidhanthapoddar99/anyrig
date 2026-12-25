//! The keys of one server, and the config that `ssh` gets for it.

use std::{fs, io, time::Duration};

use anyrig_base::files;
use anyrig_provider_contract::{Address, Keys};
use anyrig_types::cause::{Cause, Refusal};
use tokio::process::Command;

use crate::{Access, tools};

const KEY: &str = "key";
/// It is here only until the server has it.
const HOST_KEY: &str = "host-key";
pub(crate) const KNOWN_HOSTS: &str = "known-hosts";
pub(crate) const CONFIG: &str = "ssh-config";
pub(crate) const SOCKET: &str = "socket";
/// The name of the server in its own config.
pub(crate) const NAME: &str = "server";
/// How long making a key may take. It takes a few milliseconds.
const MOST: Duration = Duration::from_secs(20);

impl Access {
    /// Makes the key that opens the server and the one by which the server shows who it is, before the
    /// provider is asked for it. Nobody has seen either of them before, so whoever shows the second one later
    /// is that server.
    pub async fn make_keys(&self) -> Result<Keys, Refusal> {
        files::private_folder(&self.folder)?;
        let login = self.make_key(KEY).await?;
        let shown = self.make_key(HOST_KEY).await?;
        // Under a name of anyrig's own instead of an address, because no address is known yet.
        let known = format!("{} {shown}\n", self.server);
        files::write_private(&self.folder.join(KNOWN_HOSTS), known.as_bytes())?;
        let host = files::read_private(&self.folder.join(HOST_KEY))?;
        let host = host.and_then(|text| String::from_utf8(text).ok());
        Ok(Keys {
            login: format!("{login} anyrig-{}", self.server),
            host: host.ok_or_else(|| Refusal::internal("ssh-keygen wrote no key"))?,
        })
    }

    /// Makes one pair and gives its public half, such as `ssh-ed25519 AAAA…`.
    async fn make_key(&self, name: &str) -> Result<String, Refusal> {
        let mut command = Command::new(tools::KEYGEN);
        command
            .current_dir(&self.folder)
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "", "-f", name]);
        let done = tools::run(command, MOST).await?;
        let file = self.folder.join(format!("{name}.pub"));
        let public = fs::read_to_string(&file);
        let public = public
            .ok()
            .filter(|_| done.is_good)
            .and_then(|text| Some(text.trim().to_owned()).filter(|text| !text.is_empty()));
        // Only its text is needed, and ssh takes it from the private half.
        files::remove(&file)?;
        public.ok_or_else(|| {
            Refusal::new(
                Cause::NoSsh,
                format!("ssh-keygen made no key: {}", done.err.trim()),
                "Look at why it cannot, then try again",
            )
        })
    }

    /// Whether it is written down here where ssh answers on the server.
    pub(crate) fn is_pointed(&self) -> bool {
        self.folder.join(CONFIG).exists()
    }

    /// Writes down where ssh answers on the server.
    pub fn point_at(&self, address: &Address) -> Result<(), Refusal> {
        let text = config(self.server.as_str(), address)?;
        files::write_private(&self.folder.join(CONFIG), text.as_bytes())
    }

    /// Deletes the private half of the host key, once the server has shown that it holds it.
    pub fn drop_host_key(&self) -> Result<(), Refusal> {
        files::remove(&self.folder.join(HOST_KEY))
    }

    /// Closes the connection and deletes everything here. Only for a server that is gone.
    pub async fn forget(&self) -> Result<(), Refusal> {
        self.close().await;
        match fs::remove_dir_all(&self.folder) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                Err(files::refusal(&self.folder, "deleted", &e))
            }
            _ => Ok(()),
        }
    }
}

/// Everything that `ssh` goes by for this server. It gets nothing from anywhere else.
fn config(server: &str, address: &Address) -> Result<String, Refusal> {
    let Address { host, port, user } = address;
    // Each stands on a line of its own, and what a provider sends must not become a line that runs a program.
    let is_plain = |text: &str, also: &str| {
        !text.is_empty()
            && !text.starts_with('-')
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || also.contains(c))
    };
    if !is_plain(host, ".:-_") || !is_plain(user, ".-_") || *port == 0 {
        return Err(Refusal::new(
            Cause::NoConnection,
            format!(
                "The provider gives no usable address for server {server}: {user:?} at {host:?}, port {port}"
            ),
            "End it and start another. If that shows the same, report it",
        ));
    }
    Ok(format!(
        "# anyrig wrote this for server {server}, and writes it again at each change.
Host {NAME}
  HostName {host}
  Port {port}
  User {user}

  # Only the host key that anyrig gave this server is right, wherever the server answers.
  HostKeyAlias {server}
  HostKeyAlgorithms ssh-ed25519
  StrictHostKeyChecking yes
  UserKnownHostsFile {KNOWN_HOSTS}
  GlobalKnownHostsFile /dev/null
  UpdateHostKeys no

  # Only this key opens it: no agent, no other key, no password and no question.
  IdentityFile {KEY}
  IdentitiesOnly yes
  IdentityAgent none
  PreferredAuthentications publickey
  BatchMode yes

  # Nothing of this computer is lent to it.
  ForwardAgent no
  ForwardX11 no
  ClearAllForwardings yes

  # One connection for everything. A silent one is given up after a minute.
  ControlPath {SOCKET}
  ServerAliveInterval 15
  ServerAliveCountMax 4
  LogLevel ERROR
"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_never_becomes_a_line_of_its_own() {
        let address = |host: &str, user: &str| Address {
            host: host.to_owned(),
            port: 22,
            user: user.to_owned(),
        };
        for (host, user) in [
            ("203.0.113.7", "ubuntu"),
            ("2001:db8::7", "ec2-user"),
            ("a-1.example.com", "root"),
        ] {
            let text = config("rec_1", &address(host, user)).expect("a config");
            assert!(text.contains(&format!("HostName {host}\n  Port 22\n  User {user}\n")));
        }
        for (host, user) in [
            ("", "root"),
            ("a b", "root"),
            ("a\n  ProxyCommand touch /tmp/x", "root"),
            ("-oProxyCommand=x", "root"),
            ("%h", "root"),
            ("a", ""),
            ("a", "root\nInclude x"),
            ("a", "-l"),
        ] {
            let refusal = config("rec_1", &address(host, user)).expect_err(host);
            assert_eq!(refusal.cause, Cause::NoConnection);
        }
        let closed = Address {
            port: 0,
            ..address("a", "root")
        };
        config("rec_1", &closed).expect_err("no port");
    }
}
