//! The person's own servers in the file: how to reach each, and what the person says about it. A host key never
//! stands here, because a file that people edit is no place for what must not change by accident.

use std::path::PathBuf;

use anyrig_types::{money::Usd, own::is_plain};
use serde::{Deserialize, Serialize};

use crate::{Config, amount::dollars};

/// The port of ssh.
const PORT: u16 = 22;
/// Where work goes when nobody says. `~/.anyrig` belongs to an anyrig that may be installed there later.
pub const WORK_FOLDER: &str = "~/anyrig-work";
/// The programs that anyrig knows to lead to a server without an open port. It is a list and no free command,
/// because a line in the config that runs a program would run with the person's rights.
pub const TUNNELS: &[&str] = &["cloudflared"];
const LONGEST_NAME: usize = 64;
const LONGEST_PATH: usize = 1024;

/// One of the person's own servers. anyrig never starts or ends it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnServer {
    /// Where it answers: `user@host`, or `user@host:port`. It is no name from the person's own ssh settings,
    /// because those may send a connection elsewhere or run a program, and anyrig never reads them.
    pub ssh: String,
    #[serde(default)]
    pub description: String,
    /// What an hour costs the person. Free when it is left out.
    #[serde(default, deserialize_with = "dollars")]
    pub usd_per_hour: Option<Usd>,
    /// The path of the key that opens it. Only ssh reads that file. Without it ssh asks the person's agent.
    #[serde(default)]
    pub key: Option<String>,
    /// The name of the own server through which it is reached.
    #[serde(default)]
    pub via: Option<String>,
    /// The folder there under which anyrig works.
    #[serde(default)]
    pub folder: Option<String>,
    /// The program that leads to it, one of `TUNNELS`.
    #[serde(default)]
    pub tunnel: Option<String>,
}

/// Where a server answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reached {
    pub user: String,
    pub host: String,
    pub port: u16,
}

/// What is wrong with one value, and what to do about it.
pub type Wrong = (&'static str, String, String);

impl OwnServer {
    /// Where it answers. Each part stands on a line of an ssh config later, so only plain words are taken.
    pub fn reached(&self) -> Result<Reached, String> {
        reached(&self.ssh)
    }

    /// The folder there under which anyrig works.
    pub fn work_folder(&self) -> &str {
        self.folder
            .as_deref()
            .map_or(WORK_FOLDER, |folder| folder.trim_end_matches('/'))
    }

    /// The path of the login key here, with `home` for `~`.
    pub fn key_path(&self, home: Option<PathBuf>) -> Result<Option<PathBuf>, String> {
        let Some(key) = &self.key else {
            return Ok(None);
        };
        // ssh reads variables and quotes in a path, and a control character could begin a line of its own.
        let is_odd = |c: char| c.is_control() || matches!(c, '"' | '\'' | '$' | '\\');
        if key.is_empty() || key.len() > LONGEST_PATH || key.contains(is_odd) {
            return Err("holds a quote, a $, a backslash or something that is no text".to_owned());
        }
        let path = match key.strip_prefix("~/") {
            Some(rest) => home
                .ok_or("begins in your home, and HOME is not set")?
                .join(rest),
            None => PathBuf::from(key),
        };
        // The home may hold such a sign too.
        let is_fine =
            path.is_absolute() && path.to_str().is_some_and(|path| !path.contains(is_odd));
        if is_fine {
            Ok(Some(path))
        } else {
            Err("is no whole path. It begins with / or ~/".to_owned())
        }
    }

    /// What is wrong with it by itself.
    fn wrong(&self) -> Option<Wrong> {
        if let Err(what) = self.reached() {
            return Some((
                "ssh",
                what,
                "Write it as user@host or user@host:port".to_owned(),
            ));
        }
        // The home itself is for the moment when the path is used, because it is another one for a service.
        if let Err(what) = self.key_path(Some(PathBuf::from("/"))) {
            let fix = "Name the private key by its path, such as ~/.ssh/id_ed25519".to_owned();
            return Some(("key", what, fix));
        }
        if let Some(folder) = &self.folder {
            let is_whole = folder.starts_with('/') || folder.starts_with("~/");
            let is_safe = !folder.chars().any(char::is_control)
                && folder.len() <= LONGEST_PATH
                && !folder.trim_end_matches('/').is_empty()
                && folder.split('/').all(|part| part != ".." && part != ".");
            if !is_whole || !is_safe {
                return Some((
                    "folder",
                    format!("is no folder that anyrig can work under: {folder:?}"),
                    format!("Begin it with / or ~/, without `..`, such as {WORK_FOLDER}"),
                ));
            }
        }
        let tunnel = self.tunnel.as_deref()?;
        if !TUNNELS.contains(&tunnel) {
            return Some((
                "tunnel",
                format!("names no way that anyrig knows: {tunnel:?}"),
                format!("Use one of: {}", TUNNELS.join(", ")),
            ));
        }
        if self.via.is_some() {
            return Some((
                "tunnel",
                "stands beside `via`, and only one of the two can lead there".to_owned(),
                "Remove one of them".to_owned(),
            ));
        }
        let reached = self.reached().ok()?;
        // The person's shell runs the line with this name, and the tunnel has no other port.
        if reached.port != PORT || !is_plain(&reached.host, ".-") {
            return Some((
                "ssh",
                "is no name of a tunnel".to_owned(),
                "Write user@name with the public name of the tunnel, and no port".to_owned(),
            ));
        }
        None
    }
}

/// Reads `user@host`, `user@host:port` and `user@[2001:db8::7]:port`.
fn reached(text: &str) -> Result<Reached, String> {
    let (user, rest) = text
        .split_once('@')
        .ok_or("has no user. A name from your ssh settings is not read, only user@host")?;
    let (host, port) = match rest.strip_prefix('[') {
        Some(rest) => {
            let (host, port) = rest.split_once(']').ok_or("has a [ without its ]")?;
            (host, (!port.is_empty()).then_some(port))
        }
        // With more than one it is an address of IPv6, and it has no port behind it.
        None if rest.matches(':').count() == 1 => {
            let at = rest.find(':').unwrap_or(rest.len());
            (&rest[..at], Some(&rest[at..]))
        }
        None => (rest, None),
    };
    let port = match port {
        None => PORT,
        Some(port) => port
            .strip_prefix(':')
            .filter(|port| port.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|port| port.parse().ok())
            .filter(|port| *port > 0)
            .ok_or("has no port from 1 to 65535 behind the colon")?,
    };
    if !is_plain(user, ".-_") || !is_plain(host, ".:-_") {
        return Err(
            "holds more than letters, digits, dots, dashes and underscores in the user or the host"
                .to_owned(),
        );
    }
    Ok(Reached {
        user: user.to_owned(),
        host: host.to_owned(),
        port,
    })
}

/// Whether an own server may be called this. It stands in commands, in the file and in a path on the server.
pub fn is_name(name: &str) -> bool {
    is_plain(name, "-_") && name.len() <= LONGEST_NAME && !name.starts_with("rec_")
}

impl Config {
    /// The first thing that is wrong with an own server: its key in the file, what is wrong, and what to do.
    pub(crate) fn wrong_server(&self) -> Option<(String, String, String)> {
        for (name, server) in &self.servers {
            let key = |field: &str| format!("servers.{name}.{field}");
            if !is_name(name) {
                return Some((
                    key("ssh"),
                    "belongs to a server with a name that anyrig cannot use".to_owned(),
                    format!(
                        "Call it by at most {LONGEST_NAME} letters, digits, dashes and underscores"
                    ),
                ));
            }
            if let Some((field, what, fix)) = server.wrong() {
                return Some((key(field), what, fix));
            }
            let Some(via) = &server.via else {
                continue;
            };
            let what = match self.servers.get(via) {
                _ if via == name => "names the server itself".to_owned(),
                None => format!("names a server that is not in this file: {via:?}"),
                Some(gate) if gate.via.is_some() || gate.tunnel.is_some() => {
                    format!("names {via}, which is not reached directly itself")
                }
                Some(_) => continue,
            };
            let fix = "Name an own server in this file that this computer reaches directly";
            return Some((key("via"), what, fix.to_owned()));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ssh: &str) -> Result<(String, String, u16), String> {
        reached(ssh).map(|its| (its.user, its.host, its.port))
    }

    #[test]
    fn an_address_is_read_and_never_guessed() {
        let is = |user: &str, host: &str, port| Ok((user.to_owned(), host.to_owned(), port));
        assert_eq!(at("sid@homelab"), is("sid", "homelab", 22));
        assert_eq!(at("sid@10.0.0.7:2222"), is("sid", "10.0.0.7", 2222));
        assert_eq!(at("sid@[2001:db8::7]:23"), is("sid", "2001:db8::7", 23));
        assert_eq!(at("sid@2001:db8::7"), is("sid", "2001:db8::7", 22));
        for bad in [
            "homelab",
            "@homelab",
            "sid@",
            "sid@-oProxyCommand=x",
            "-l@a",
            "sid@a\n  ProxyCommand touch x",
            "sid@a:0",
            "sid@a:70000",
            "sid@a:+22",
            "sid@a:",
            "sid@[::1",
            "sid@[::1]22",
            "sid@%h",
            "sid@x;touch y",
            "a@b@c",
        ] {
            assert!(at(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_path_of_a_key_never_becomes_more_than_a_path() {
        let of = |key: &str| {
            let server = OwnServer {
                key: Some(key.to_owned()),
                ..OwnServer::default()
            };
            server.key_path(Some(PathBuf::from("/home/ada")))
        };
        let good = of("~/.ssh/id_ed25519").expect("a path");
        assert_eq!(good, Some(PathBuf::from("/home/ada/.ssh/id_ed25519")));
        assert!(of("/tmp/a b%h").is_ok());
        for bad in [
            "",
            "id",
            "~sid/id",
            "/a\nInclude x",
            "/a\"b",
            "/${X}",
            "/a\\b",
            "/a\0",
        ] {
            assert!(of(bad).is_err(), "{bad:?}");
        }
    }
}
