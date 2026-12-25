//! One of the person's own servers. It is no rented server: nobody starts, ends or bills it through anyrig, so
//! nothing here holds an end, a price that a provider asks, or money set aside.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::specs::Specs;

/// The word that stands where a rented server has its provider.
pub const OWN: &str = "own";
/// The longest name of a host or of a user that a system takes.
const LONGEST: usize = 255;

/// What anyrig found out about it. What the person writes about it stands in config.toml, and never here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OwnServer {
    /// The public key by which it shows who it is, such as `ssh-ed25519 AAAA…`, as a person confirmed it. No
    /// two open records have the same one.
    pub host_key: String,
    /// The same key as people compare it, such as `SHA256:…`.
    pub fingerprint: String,
    #[schemars(with = "String")]
    pub confirmed_at: Timestamp,
    /// The last time that it was asked how it is, and what came of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<Asked>,
    /// What it said the last time that it answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<Checked>,
    /// When the person took it out of anyrig. Nothing on it changed by that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub forgotten_at: Option<Timestamp>,
}

/// What came of asking a server how it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Asked {
    #[schemars(with = "String")]
    pub at: Timestamp,
    pub reach: Reach,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Reach {
    Reachable,
    /// It is off, or nothing leads to it from here.
    NotReachable,
    /// Something answers there with another host key than the confirmed one.
    AnotherHostKey,
    /// It answers, and does not take the person's key.
    LoginRefused,
}

/// What the machine said about itself. What it did not say is nothing here, and never a zero.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Checked {
    #[schemars(with = "String")]
    pub at: Timestamp,
    /// Such as `Ubuntu 24.04.2 LTS` or `macOS 15.1`.
    pub system: Option<String>,
    pub specs: Specs,
    pub free_memory_mib: Option<u64>,
    /// Free where its work folder is.
    pub free_disk_mib: Option<u64>,
    /// How many processes wanted to run at once over the last minute, in hundredths.
    pub load_percent: Option<u64>,
    /// Tools that anyrig or its work needs and that are not there. Nothing when that is not known.
    pub tools_missing: Option<Vec<String>>,
    /// How far its clock is ahead of this computer's. Behind is below zero.
    pub clock_off_seconds: Option<i64>,
}

impl Checked {
    pub fn is_a_mac(&self) -> bool {
        let system = self.system.as_deref();
        system.is_some_and(|system| system.starts_with("macOS") || system == "Darwin")
    }
}

/// A process on a server. Its number alone is not enough, because a system gives numbers out again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Process {
    pub number: u32,
    /// When it started, in the server's own words. Another process with this number has another one.
    pub born: String,
}

/// Whether a word is safe on a line of an ssh config: letters, digits and `also`, and no dash in front. Such a
/// word never becomes an option or a second line.
pub fn is_plain(text: &str, also: &str) -> bool {
    !text.is_empty()
        && text.len() <= LONGEST
        && !text.starts_with('-')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || also.contains(c))
}

/// The kinds of host key that anyrig takes, which the sshd of today's systems makes, each with the ways to sign
/// that prove it.
const KINDS: [(&str, &str); 5] = [
    ("ssh-ed25519", "ssh-ed25519"),
    ("ecdsa-sha2-nistp256", "ecdsa-sha2-nistp256"),
    ("ecdsa-sha2-nistp384", "ecdsa-sha2-nistp384"),
    ("ecdsa-sha2-nistp521", "ecdsa-sha2-nistp521"),
    ("ssh-rsa", "rsa-sha2-512,rsa-sha2-256"),
];

/// Every way to sign that a first look takes.
pub const ALGORITHMS: &str = "ssh-ed25519,ecdsa-sha2-nistp256,ecdsa-sha2-nistp384,ecdsa-sha2-nistp521,rsa-sha2-512,rsa-sha2-256";

/// How a server proves that it holds this public key. Nothing when the text is no key of a kind that anyrig
/// takes, because it becomes a line of a file that ssh goes by.
pub fn algorithms_of(host_key: &str) -> Option<&'static str> {
    let (kind, key) = host_key.split_once(' ')?;
    let (_, algorithms) = KINDS.iter().find(|(name, _)| *name == kind)?;
    let is_key = (40..=4096).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"+/=".contains(&byte));
    is_key.then_some(algorithms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_key_is_one_line_of_a_known_kind() {
        let key = "A".repeat(68);
        assert_eq!(
            algorithms_of(&format!("ssh-rsa {key}")),
            Some("rsa-sha2-512,rsa-sha2-256")
        );
        for other in [
            String::new(),
            format!("ssh-dss {key}"),
            format!("ssh-ed25519 {key} me@home"),
            format!("ssh-ed25519 {key}\n* ssh-ed25519 {key}"),
            "ssh-ed25519 AAAA".to_owned(),
        ] {
            assert_eq!(algorithms_of(&other), None, "{other:?}");
        }
    }

    #[test]
    fn a_plain_word_is_no_option_and_no_second_line() {
        for good in ["a-1.example.com", "2001:db8::7", "sid_1"] {
            assert!(is_plain(good, ".:-_"), "{good}");
        }
        let long = "a".repeat(10_000);
        for bad in [
            "",
            "-oProxyCommand=x",
            "a\nb",
            "%h",
            "${X}",
            "a b",
            "a\0",
            "é",
            &long,
        ] {
            assert!(!is_plain(bad, ".:-_"), "{bad:?}");
        }
    }
}
