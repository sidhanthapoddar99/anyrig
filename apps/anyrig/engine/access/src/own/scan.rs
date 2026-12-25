//! The first look at the host key of an own server. It is the one place where a key is learned, and nothing is
//! done with it before a person has confirmed it.

use std::fs;

use anyrig_base::{files, home::Home};
use anyrig_types::{
    cause::{Cause, Refusal},
    own::algorithms_of,
};
use tokio::process::Command;

use crate::{
    Known, Limits, Own,
    connection::{TELLS, gate_fails, ssh_in, why_own},
    keys::{KNOWN_HOSTS, NAME},
    tools::{self, KEYGEN},
};

/// What the first look goes by and what it leaves, in the folder with the server's keys.
const CONFIG: &str = "first-look.config";
const SEEN: &str = "first-look.known-hosts";
const LOG: &str = "first-look.log";

/// Asks a server which host key it shows, without a login. `ssh` itself asks and not `ssh-keyscan`, because that
/// one has no way through a server in between.
pub async fn first_look(home: &Home, own: &Own, limits: Limits) -> Result<Known, Refusal> {
    let folder = home.keys(&own.alias);
    files::private_folder(&folder)?;
    let config = own.look_config(SEEN)?;
    files::write_private(&folder.join(CONFIG), config.as_bytes())?;
    files::write_private(&folder.join(LOG), b"")?;
    if let Some(via) = &own.via {
        via.login.is_there(&via.name)?;
        // The one in between is held to its confirmed key, also now.
        let known = own.known_hosts(own.known.is_some())?;
        files::write_private(&folder.join(KNOWN_HOSTS), known.as_bytes())?;
    }
    let seen = folder.join(SEEN);
    files::remove(&seen)?;
    let mut command = ssh_in(&folder, CONFIG, &limits);
    command.args(TELLS).args(["-E", LOG, NAME, "true"]);
    // The login fails, and that is right. What counts is the line that ssh has written by then.
    let done = tools::run(command, limits.connect * 2).await?;
    let text = fs::read_to_string(&seen).unwrap_or_default();
    let shown = text
        .lines()
        .find_map(|line| line.strip_prefix(own.alias.as_str())?.strip_prefix(' '));
    let Some(key) = shown.map(str::trim) else {
        let said = fs::read_to_string(folder.join(LOG)).unwrap_or_default();
        let said = if said.trim().is_empty() {
            done.err
        } else {
            said
        };
        // Both show a host key, and only one of the two is the one that failed.
        if let Some(gate) = own.via.as_deref()
            && let Some(why) = gate_fails(gate, &folder, CONFIG, &limits).await?
        {
            return Err(why);
        }
        return Err(why_own(own, &said));
    };
    if algorithms_of(key).is_none() {
        return Err(Refusal::new(
            Cause::HostKey,
            "The server shows a host key of a kind that anyrig does not take",
            "Give it an ed25519 host key: ssh-keygen -A on the server",
        ));
    }
    let fingerprint = fingerprint(home, own).await?;
    files::remove(&seen)?;
    files::remove(&folder.join(CONFIG))?;
    files::remove(&folder.join(LOG))?;
    Ok(Known {
        key: key.to_owned(),
        fingerprint,
    })
}

/// The key as people compare it, by the system's own program.
async fn fingerprint(home: &Home, own: &Own) -> Result<String, Refusal> {
    let mut command = Command::new(KEYGEN);
    command
        .current_dir(home.keys(&own.alias))
        .args(["-l", "-E", "sha256", "-f", SEEN]);
    let done = tools::run(command, crate::LIMITS.connect).await?;
    let word = done
        .out
        .split_whitespace()
        .find(|word| word.starts_with("SHA256:"));
    word.filter(|_| done.is_good)
        .map(str::to_owned)
        .ok_or_else(|| {
            Refusal::new(
                Cause::NoSsh,
                format!("ssh-keygen cannot read the host key: {}", done.err.trim()),
                "Look at why it cannot, then try again",
            )
        })
}
