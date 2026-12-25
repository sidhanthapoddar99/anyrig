//! `[pools.<name>]`: servers that are kept ready, as the person describes them.
//!
//! Only this file describes a pool. An `anyrig.toml` with such a table is refused like every key that it may not
//! hold, because it comes with a cloned repo and would spend money. A pool that stands here starts nothing: the
//! person turns it on, once, with its most dollars a day.

use std::str::FromStr;

use anyrig_types::money::Usd;
use jiff::{SignedDuration, civil::Time};
use serde::{Deserialize, Serialize, Serializer};

use crate::{Config, amount::dollars};

const MOST_READY: u32 = 10;
const MOST_DAYS: u32 = 90;
/// Less would end a server that somebody is just about to ask for, right after its start was paid.
const LEAST_IDLE: SignedDuration = SignedDuration::from_mins(5);

/// One pool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Pool {
    /// The account that pays. The default is `defaults.account`.
    pub account: Option<String>,
    /// The provider's own word for the size of a server.
    #[serde(rename = "type")]
    pub server_type: Option<String>,
    /// What a server needs instead of a type, such as `cpus=8,mem=32G`.
    pub need: Option<String>,
    pub region: Option<String>,
    /// Whether the servers may be spot servers, which the provider can take back.
    pub spot: bool,
    /// The image of its own that each one starts from, by its name.
    pub image: Option<String>,
    /// How many wait.
    pub ready: u32,
    /// How long each one may live.
    pub hours: u32,
    /// How long nobody may ask for one before the pool rests, such as `30m`.
    pub idle: String,
    /// Only then are servers kept, by this computer's clock, such as `09:00-19:00`.
    pub open: Option<String>,
    /// For how many days a yes holds. The pool turns itself off then, and somebody may turn it on again.
    pub days: u32,
    /// The most dollars in 24 hours, for the servers that wait and those that work. It has no default.
    #[serde(deserialize_with = "dollars", serialize_with = "as_dollars")]
    pub day: Option<Usd>,
}

/// As a person writes it, because it is read again in the same way: a pool that is on keeps what somebody agreed to.
fn as_dollars<S: Serializer>(amount: &Option<Usd>, serializer: S) -> Result<S::Ok, S::Error> {
    let text = amount.map(|amount| {
        let micros = amount.micros();
        format!("{}.{:06}", micros / 1_000_000, micros % 1_000_000)
    });
    text.serialize(serializer)
}

impl Default for Pool {
    fn default() -> Self {
        Self {
            account: None,
            server_type: None,
            need: None,
            region: None,
            spot: false,
            image: None,
            ready: 1,
            hours: 2,
            idle: "30m".to_owned(),
            open: None,
            days: 7,
            day: None,
        }
    }
}

/// The key that is wrong, what is wrong with it, and what to do.
type Wrong = (&'static str, String, String);

impl Pool {
    /// How long nobody may ask before it rests. Nothing when it is no such time.
    pub fn idle(&self) -> Option<SignedDuration> {
        let time = SignedDuration::from_str(&self.idle).ok()?;
        (time >= LEAST_IDLE).then_some(time)
    }

    /// From when until when servers are kept. The second one may be the earlier one, and then it goes past
    /// midnight. The outer `None` says that it cannot be read.
    pub fn open(&self) -> Option<Option<(Time, Time)>> {
        let Some(text) = &self.open else {
            return Some(None);
        };
        let (from, to) = text.split_once('-')?;
        let time = |text: &str| Time::strptime("%H:%M", text.trim()).ok();
        let both = (time(from)?, time(to)?);
        (both.0 != both.1).then_some(Some(both))
    }

    pub(crate) fn check(&self, config: &Config) -> Result<(), Wrong> {
        let wrong = |key, what: String, fix: &str| Err((key, what, fix.to_owned()));
        if let Some(name) = &self.account
            && !config.accounts.contains_key(name)
        {
            let what = format!("names an account that is not in this file: {name}");
            return wrong("account", what, "Name one of the accounts in this file");
        }
        if self.account.is_none() && config.defaults.account.is_none() {
            return wrong(
                "account",
                "is missing, and there is no defaults.account".to_owned(),
                "Name the account that pays",
            );
        }
        let account = self.account.as_ref().or(config.defaults.account.as_ref());
        let its = account.and_then(|name| config.accounts.get(name));
        if its.is_none() {
            let what = "leads to no account in this file, through defaults.account".to_owned();
            return wrong("account", what, "Name the account that pays");
        }
        if self.server_type.is_some() == self.need.is_some() {
            return wrong(
                "type",
                "and `need` cannot both be there, or both be missing".to_owned(),
                "Give one of the two, such as type = \"c7i.2xlarge\" or need = \"cpus=8,mem=32G\"",
            );
        }
        if self.ready == 0 || self.ready > MOST_READY {
            let fix = format!("Use 1 to {MOST_READY}");
            return wrong("ready", format!("is {}", self.ready), &fix);
        }
        if self.hours == 0 || self.hours > config.caps.hours {
            let fix = format!("Use 1 to {}, which is caps.hours", config.caps.hours);
            return wrong("hours", format!("is {}", self.hours), &fix);
        }
        if self.idle().is_none() {
            let what = format!(
                "is {}, and it has to be a time of 5 minutes or more",
                self.idle
            );
            return wrong("idle", what, "Write it such as 30m or 1h");
        }
        if self.open().is_none() {
            let what = format!("is {}", self.open.as_deref().unwrap_or_default());
            return wrong("open", what, "Write it such as 09:00-19:00");
        }
        if self.days == 0 || self.days > MOST_DAYS {
            let fix = format!("Use 1 to {MOST_DAYS}. Nobody pays for a pool that is forgotten");
            return wrong("days", format!("is {}", self.days), &fix);
        }
        if self.day.is_none_or(|day| day == Usd::ZERO) {
            return wrong(
                "day",
                "is missing, so nothing would stop its cost".to_owned(),
                "Write the most dollars that this pool may spend in 24 hours, such as day = 10",
            );
        }
        Ok(())
    }
}
