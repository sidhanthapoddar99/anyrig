//! What the accounts have already paid for: reservations and savings plans.
//!
//! anyrig looks at them, so that a person uses them first. It never buys, changes, shares or gives one back, and no
//! provider has a call for that. The caps go on counting the full price of every server, because a discount can go
//! to another server of the company at any moment.

mod paid;

use std::time::Duration;

use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_provider_contract::Reservation;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    words::{Times, price, span},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(crate) use paid::Paid;

use crate::{
    Providers,
    ask::within,
    beforehand::apart,
    share::{Heard, Question, ask_within},
    whose::{Place, Whose, each},
};

/// How long one account may take. All of them are asked at the same time.
pub const LIMIT: Duration = Duration::from_secs(45);
/// The name that the shared answers have.
pub(crate) const LIST: &str = "reservations";

/// What one login has in one region, and when the provider was asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Told {
    pub(crate) at: Timestamp,
    pub(crate) reservations: Vec<Reservation>,
}

/// Something that an account has paid for already.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Reserved {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    /// The provider's own ID of it.
    pub id: String,
    /// The provider's own word, such as `savings plan`.
    pub kind: String,
    /// Nothing when it holds in every region.
    pub region: Option<String>,
    /// Nothing when it is for more than one type.
    pub server_type: Option<String>,
    pub count: Option<u32>,
    /// How many of them nobody uses. Nothing when the provider does not say it. That is not zero.
    pub free: Option<u32>,
    pub price_per_hour: Option<Usd>,
    /// The price in words. What the provider does not say is not known, and never free.
    pub price: String,
    #[schemars(with = "Option<String>")]
    pub ends: Option<Timestamp>,
    /// When it ends, in words.
    pub ends_says: String,
    /// Whether it holds machines that bill while nobody uses them, and some of those are free now.
    pub is_wasted: bool,
}

/// What all accounts that were asked have paid for. What bills unused stands first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Listing {
    pub reserved: Vec<Reserved>,
    /// Each account that was asked, and what came of it. One with a problem may have some that nobody knows of.
    pub asked: Vec<Asked>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Asked {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    pub region: Option<String>,
    /// How many it has. Nothing when it could not be found out.
    pub count: Option<usize>,
    /// How long ago the provider said so, in words.
    pub age: Option<String>,
    /// Why it is an old answer, when the provider was asked and gave no new one.
    pub old: Option<String>,
    pub problem: Option<Refusal>,
}

/// Whether the account has paid already for a server that is about to start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Covered {
    /// The provider says that a place for exactly this type is free.
    Yes,
    /// There is something that this server may get, and nobody can tell for certain.
    Maybe,
    No,
    /// The provider gave no new answer, or it has no such thing.
    #[default]
    NotKnown,
}

/// Whether it holds machines, which bill also while nobody uses them. A discount only lowers the price of what runs
/// anyway. The providers have a word of their own for each, and all of them say "capacity" for the first.
fn holds_machines(kind: &str) -> bool {
    kind.to_lowercase().contains("capacity")
}

fn free(one: &Reservation) -> Option<u32> {
    Some(one.count?.saturating_sub(one.used?))
}

/// Which of these is for a server of this type, and how certain that is. `started` is how many servers of the type
/// this computer started since the provider was asked, because each of them may have taken a free place.
pub(crate) fn covers<'a>(
    told: &'a [Reservation],
    server_type: &str,
    region: &str,
    started: u32,
    now: Timestamp,
) -> (Covered, Option<&'a Reservation>) {
    let is_open = |one: &&Reservation| one.ends.is_none_or(|end| end > now);
    let is_here = |one: &&Reservation| one.region.as_deref().is_none_or(|its| its == region);
    let fits = |one: &&Reservation| {
        one.server_type
            .as_deref()
            .is_none_or(|its| its == server_type)
    };
    let all: Vec<_> = told
        .iter()
        .filter(is_open)
        .filter(is_here)
        .filter(fits)
        .collect();
    let exact = all.iter().filter(|one| one.server_type.is_some());
    let places = exact.clone().filter_map(|one| free(one)).sum::<u32>();
    if places > started {
        let one = exact
            .clone()
            .find(|one| free(one).is_some_and(|free| free > 0));
        return (Covered::Yes, one.copied());
    }
    // One that names no type is for several, and nobody says whether this is one of them. Where every place is known
    // and taken there is nothing left to hope for.
    let may_be =
        |one: &&&Reservation| free(one).is_none_or(|free| free > 0 && one.server_type.is_none());
    let open = all.iter().find(may_be);
    match open {
        Some(one) => (Covered::Maybe, Some(one)),
        None => (Covered::No, None),
    }
}

/// What this login has in this region. `None` where the provider has no such thing.
pub(crate) fn of(place: &Place<'_>, limit: Duration) -> Result<Option<Heard<Told>>, Refusal> {
    let Some(market) = place.provider.market() else {
        return Ok(None);
    };
    let question = Question {
        list: LIST,
        provider: place.provider.name(),
        profile: place.profile,
        region: place.region,
    };
    let heard = ask_within(place.home, question, place.fresh, limit, |left| {
        // Before the question, because the answer may miss a server that starts meanwhile. That one then counts as
        // one more that took a place, and no place is called free that is not.
        let at = place.clock.now();
        let reservations = apart(within(left, market.reservations(place.region)))?;
        Ok(Told { at, reservations })
    });
    match heard {
        Ok(heard) => Ok(Some(heard)),
        Err(why) if why.cause == Cause::Unsupported => Ok(None),
        Err(why) => Err(why),
    }
}

impl Reserved {
    fn of(account: &str, provider: &str, one: Reservation, now: Timestamp, times: &Times) -> Self {
        let free = free(&one);
        Self {
            account: account.to_owned(),
            provider: provider.to_owned(),
            is_wasted: holds_machines(&one.kind) && free.is_some_and(|free| free > 0),
            free,
            price: one
                .price_per_hour
                .map_or_else(|| "not known".to_owned(), price),
            ends_says: one.ends.map_or_else(
                || "not known".to_owned(),
                |end| format!("{}, in {}", times.whole(end), span(end.duration_since(now))),
            ),
            id: one.id,
            kind: one.kind,
            region: one.region,
            server_type: one.server_type,
            count: one.count,
            price_per_hour: one.price_per_hour,
            ends: one.ends,
        }
    }
}

/// Asks every account at once, and waits no longer than `limit` for any of them.
pub fn list(
    providers: Providers,
    home: &Home,
    config: &Config,
    whose: &Whose,
    times: &Times,
    limit: Duration,
) -> Result<Listing, Refusal> {
    let all = each(
        providers,
        home,
        config,
        (whose, LIST),
        limit,
        of,
        cannot_see,
    )?;
    let now = (providers.clock)(home.root()).now();
    let (mut reserved, mut asked) = (Vec::new(), Vec::new());
    for its in all {
        let mut one = Asked {
            account: its.account,
            provider: its.provider,
            region: its.region,
            count: None,
            age: None,
            old: None,
            problem: None,
        };
        match its.said {
            Ok(Heard { answer, old }) => {
                one.count = Some(answer.reservations.len());
                one.age = Some(span(now.duration_since(answer.at)));
                one.old = old;
                let (account, provider) = (&one.account, &one.provider);
                let all = answer.reservations.into_iter();
                reserved.extend(all.map(|its| Reserved::of(account, provider, its, now, times)));
            }
            Err(why) => one.problem = Some(why),
        }
        asked.push(one);
    }
    // What bills for nothing comes first, and then what ends first.
    reserved.sort_by(|a, b| {
        let key = |its: &Reserved| {
            let ends = its.ends.unwrap_or(Timestamp::MAX);
            (!its.is_wasted, ends, its.account.clone(), its.id.clone())
        };
        key(a).cmp(&key(b))
    });
    Ok(Listing { reserved, asked })
}

fn cannot_see(title: &str) -> Refusal {
    Refusal::new(
        Cause::Unsupported,
        format!("anyrig cannot see what an account has reserved at {title}"),
        "Look into the provider's own console",
    )
}

#[cfg(test)]
mod tests;
