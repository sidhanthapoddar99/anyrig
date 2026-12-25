//! A host key that nobody but the server has ever seen.
//!
//! The first one came to the server with its start, and at a provider the data of a start can be read later, on
//! some by everybody on the server. So once the server has shown that one, it makes itself another, and this
//! computer learns it over the connection that is already certain.

use std::time::{Duration, Instant};

use anyrig_base::{files, steps};
use anyrig_types::cause::{Cause, Refusal};
use tokio::time::sleep;

use crate::{Access, keys::KNOWN_HOSTS};

/// `make` prints the public half of a new key, which lies beside the one in use. `use` puts it in its place, and
/// has sshd read it. A container has no systemd, so there the sshd whose number stands in its file is told. It is
/// told only where no systemd runs, because that file can name another sshd on a whole machine.
const SCRIPT: &str = "k=/etc/ssh/ssh_host_ed25519_key
case $1 in
  make) rm -f \"$k.new\" \"$k.new.pub\" && ssh-keygen -q -t ed25519 -N '' -C '' -f \"$k.new\" && cat \"$k.new.pub\" ;;
  use) mv -f \"$k.new\" \"$k\" && mv -f \"$k.new.pub\" \"$k.pub\" && sync &&
    { systemctl reload ssh || systemctl reload sshd ||
      { [ ! -d /run/systemd/system ] && p=$(cat /run/sshd.pid) && [ \"$p\" -gt 0 ] &&
        grep -q sshd \"/proc/$p/cmdline\" && kill -s HUP \"$p\"; }; } ;;
esac";
/// Between two tries to see the new key. The server's sshd starts anew with it, and is away for a moment.
const PAUSE: Duration = Duration::from_millis(100);

impl Access {
    /// Has the server make itself a new host key, and from then on takes no other one. Until the server shows
    /// the new one, both are known here, so a program that dies in between can still reach it.
    pub async fn renew_host_key(&self) -> Result<(), Refusal> {
        let made = self.root_step(SCRIPT, &["make"]).await?.map_err(failed)?;
        let made = made.trim();
        if !is_key(made) {
            return Err(failed("what it made is no host key"));
        }
        steps::reached("host-key.made");
        let first = files::read_private(&self.folder.join(KNOWN_HOSTS))?;
        let first = first.and_then(|text| String::from_utf8(text).ok());
        let first = first.ok_or_else(|| Refusal::internal("no host key is known here"))?;
        let new = format!("{} {made}\n", self.server);
        let know =
            |text: &str| files::write_private(&self.folder.join(KNOWN_HOSTS), text.as_bytes());
        know(&format!("{first}{new}"))?;
        steps::reached("host-key.known");
        self.root_step(SCRIPT, &["use"]).await?.map_err(failed)?;
        steps::reached("host-key.used");
        know(&new)?;
        self.see_new_key().await?;
        steps::reached("host-key.seen");
        Ok(())
    }

    /// Opens connections until one of them shows the only host key that is known now.
    async fn see_new_key(&self) -> Result<(), Refusal> {
        let began = Instant::now();
        loop {
            // The open one has shown the old key.
            self.close().await;
            match self.answers().await {
                Ok(()) => return Ok(()),
                Err(why) if began.elapsed() >= self.limits.connect => return Err(why),
                Err(_) => sleep(PAUSE).await,
            }
        }
    }
}

/// A public key as `ssh-keygen` prints it. It becomes a line of a file that `ssh` goes by.
fn is_key(text: &str) -> bool {
    text.strip_prefix("ssh-ed25519 ").is_some_and(|key| {
        key.len() == 68
            && key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"+/=".contains(&byte))
    })
}

fn failed(why: impl std::fmt::Display) -> Refusal {
    Refusal::new(
        Cause::HostKey,
        format!("The server could not make itself a new host key: {why}"),
        "Try again. If it stays, try another image or type",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_plain_key_is_a_key() {
        let key = format!("ssh-ed25519 {}", "A".repeat(68));
        assert!(is_key(&key));
        for other in [
            "",
            "ssh-ed25519 AAAA",
            &key.replace("ed25519", "rsa"),
            &format!("{key} anyrig"),
            &format!("{key}\n* {key}"),
            &key.replacen('A', "\n", 1),
        ] {
            assert!(!is_key(other), "{other:?}");
        }
    }
}
