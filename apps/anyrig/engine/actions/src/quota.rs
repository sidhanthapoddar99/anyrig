//! How many servers a provider lets an account have at once, and how close it is to that.
//!
//! What nobody knows is said as such: it never refuses a start and never says that there is room.

mod room;
#[cfg(test)]
mod tests;

use std::time::Duration;

use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_provider_contract::Quota;
use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
    words::span,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(crate) use room::{Room, room_for};

pub use crate::whose::Whose;
use crate::{
    Providers,
    ask::within,
    beforehand::apart,
    form::paid,
    share::{Heard, Question, ask_within, heard_before},
    whose::{Place, each},
};

/// How long one account may take. All of them are asked at the same time.
pub const LIMIT: Duration = Duration::from_secs(45);
/// How long a start waits for the quotas. They only save it a refusal of the provider's own.
const FOR_A_START: Duration = Duration::from_secs(15);
/// The name that the shared answers have.
pub(crate) const LIST: &str = "quotas";
/// From this share on an account is close to a quota, in percent.
const CLOSE: u64 = 80;

/// The quotas of one login in one region, and when the provider had answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Told {
    pub(crate) at: Timestamp,
    pub(crate) quotas: Vec<Quota>,
    /// Whether the provider said it to this very question. It is not kept, so whoever hears it from somebody else sees
    /// that it is no answer to theirs.
    #[serde(skip)]
    pub(crate) is_new: bool,
}

/// One quota of an account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Limit {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    pub region: String,
    /// The provider's own name of it.
    pub name: String,
    /// How the servers that it counts are paid for. Nothing when it counts all of them.
    pub capacity: Option<Capacity>,
    /// What it counts, such as CPUs.
    pub measure: String,
    pub most: u64,
    /// Nothing when the provider does not say it. That is not zero.
    pub used: Option<u64>,
    /// How much is in use, in words.
    pub used_says: String,
    pub allowed_says: String,
    /// In whole percent. More than 100 when the quota was lowered under what runs.
    pub percent: Option<u64>,
    /// Whether at least four fifths of it are used.
    pub is_close: bool,
    /// How a person asks the provider for more. anyrig never does it.
    pub more: Option<String>,
}

/// The quotas of all accounts that were asked, the fullest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Limits {
    pub quotas: Vec<Limit>,
    /// Each account that was asked, and what came of it. One without an answer has no quota in the list.
    pub asked: Vec<AskedLimits>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct AskedLimits {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    pub region: Option<String>,
    /// How long ago the provider said so, in words.
    pub age: Option<String>,
    /// Why it is an old answer, when the provider was asked and gave no new one.
    pub old: Option<String>,
    pub problem: Option<Refusal>,
}

/// The quotas of this login in this region. Several programs that ask at once ask the provider once. `None` where
/// the provider has no quotas at all.
pub(crate) fn of(place: &Place<'_>, limit: Duration) -> Result<Option<Heard<Told>>, Refusal> {
    let Some(market) = place.provider.market() else {
        return Ok(None);
    };
    let question = question(place.provider.name(), place.profile, place.region);
    let heard = ask_within(place.home, question, place.fresh, limit, |left| {
        let quotas = apart(within(left, market.quotas(place.region)))?;
        Ok(Told {
            // After the answer, because it may have a server that started since the question. To count that one twice
            // would refuse a start that has room.
            at: place.clock.now(),
            quotas,
            is_new: true,
        })
    });
    match heard {
        Ok(heard) => Ok(Some(heard)),
        Err(why) if why.cause == Cause::Unsupported => Ok(None),
        Err(why) => Err(why),
    }
}

pub(crate) fn for_a_start(place: &Place<'_>) -> Result<Option<Heard<Told>>, Refusal> {
    of(place, FOR_A_START)
}

/// What somebody heard about another account a while ago. A person is only told where to look, so an answer of
/// the last day is good enough for that.
pub(crate) fn before(home: &Home, provider: &str, profile: &str, region: &str) -> Option<Told> {
    let day = Duration::from_hours(24);
    heard_before(home, question(provider, profile, region), day)
}

const fn question<'a>(provider: &'a str, profile: &'a str, region: &'a str) -> Question<'a> {
    Question {
        list: LIST,
        provider,
        profile,
        region,
    }
}

impl Limit {
    fn of(account: &str, provider: &str, quota: Quota) -> Self {
        let percent = quota.used.and_then(|used| match quota.most {
            // Nothing is allowed, so whatever is used is all there is.
            0 => Some(100),
            most => used.checked_mul(100).map(|used| used / most),
        });
        let amount = |number: u64| format!("{number} {}", quota.measure);
        Self {
            account: account.to_owned(),
            provider: provider.to_owned(),
            region: quota.region,
            used_says: quota.used.map_or_else(|| "not known".to_owned(), amount),
            allowed_says: format!("{} {}", quota.most, quota.measure),
            name: quota.name,
            capacity: quota.capacity,
            measure: quota.measure,
            most: quota.most,
            used: quota.used,
            is_close: percent.is_some_and(|its| its >= CLOSE) && quota.used != Some(0),
            percent,
            more: quota.more,
        }
    }

    /// Such as "Running On-Demand servers, on demand: 28 vCPUs of 32 are used".
    pub fn says(&self) -> String {
        let how = self.capacity.map(paid);
        let how = how.map(|how| format!(", {how}")).unwrap_or_default();
        format!(
            "{}{how}: {} of {} {} are used in {}",
            self.name,
            self.used
                .map_or_else(|| "an unknown number".to_owned(), |used| used.to_string()),
            self.most,
            self.measure,
            self.region
        )
    }
}

/// Asks every account at once, and waits no longer than `limit` for any of them.
pub fn list(
    providers: Providers,
    home: &Home,
    config: &Config,
    whose: &Whose,
    limit: Duration,
) -> Result<Limits, Refusal> {
    let all = each(providers, home, config, (whose, LIST), limit, of, no_quotas)?;
    let now = (providers.clock)(home.root()).now();
    let (mut quotas, mut asked) = (Vec::new(), Vec::new());
    for its in all {
        let mut one = AskedLimits {
            account: its.account,
            provider: its.provider,
            region: its.region,
            age: None,
            old: None,
            problem: None,
        };
        match its.said {
            Ok(Heard { answer, old }) => {
                one.age = Some(span(now.duration_since(answer.at)));
                one.old = old;
                let all = answer.quotas.into_iter();
                quotas.extend(all.map(|quota| Limit::of(&one.account, &one.provider, quota)));
            }
            Err(why) => one.problem = Some(why),
        }
        asked.push(one);
    }
    // What nobody knows stands last, and always in the same order.
    quotas.sort_by(|a, b| {
        let key = |its: &Limit| (its.account.clone(), its.region.clone(), its.name.clone());
        b.percent.cmp(&a.percent).then_with(|| key(a).cmp(&key(b)))
    });
    Ok(Limits { quotas, asked })
}

fn no_quotas(title: &str) -> Refusal {
    Refusal::new(
        Cause::Unsupported,
        format!("{title} says no quotas"),
        "Start a server, and it says then whether there is room",
    )
}
