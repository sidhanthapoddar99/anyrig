//! What one type of server cost over the last days.

use std::time::Duration;

use anyrig_base::home::Home;
use anyrig_catalog::history::{self, PAST_STAYS, Past};
use anyrig_config::Config;
use anyrig_provider_contract::PricePoint;
use anyrig_store::{
    Store,
    catalog::{ListKey, Series, Source},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    server::Capacity,
    specs::NOT_KNOWN,
    words::price,
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    Providers,
    ask::{Ask, at_once},
    lists::{ANY, Around, Asking, Named, is_unsupported, meant},
    run,
};

/// How long one provider may take to tell the past of one type.
pub const LIMIT: Duration = Duration::from_secs(45);

/// Which price is meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The provider's own word for the type, or the model and count of GPUs on a market, such as `1 × RTX 4090`.
    pub what: String,
    pub account: Option<String>,
    /// Without one each account's own.
    pub region: Option<String>,
    pub capacity: Capacity,
    pub asking: Asking,
}

/// The past of one price at every account that has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Prices {
    pub what: String,
    pub capacity: Capacity,
    /// How many days a line has.
    pub days: u32,
    pub prices: Vec<PriceView>,
    /// The accounts whose provider was asked and gave no answer. What anyrig saw itself is shown all the same.
    pub problems: Vec<PriceProblem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PriceView {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    pub region: String,
    pub now: Option<Usd>,
    pub now_text: String,
    pub lowest: Option<Usd>,
    pub lowest_text: String,
    pub highest: Option<Usd>,
    pub highest_text: String,
    /// The highest price of each day, the oldest first. A day that nobody saw is empty.
    pub line: Vec<Option<Usd>>,
    /// Whether the provider told this past, or anyrig saw it itself.
    pub source: Teller,
    #[schemars(with = "Option<String>")]
    pub since: Option<Timestamp>,
    /// How often the provider takes such a server back. No provider here tells it yet.
    pub taken_back: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Teller {
    Provider,
    Seen,
}

impl Teller {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Provider => "told by the provider",
            Self::Seen => "seen by anyrig",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PriceProblem {
    pub account: String,
    pub problem: Refusal,
}

fn text(amount: Option<Usd>) -> String {
    amount.map_or_else(|| NOT_KNOWN.to_owned(), price)
}

fn view(named: &Named, past: Past) -> PriceView {
    PriceView {
        account: named.0.clone(),
        provider: named.1.provider.clone(),
        region: past.of.region,
        now: past.now,
        now_text: text(past.now),
        lowest: past.lowest,
        lowest_text: text(past.lowest),
        highest: past.highest,
        highest_text: text(past.highest),
        line: past.line,
        source: match past.source {
            Source::Provider => Teller::Provider,
            Source::Seen => Teller::Seen,
        },
        since: past.since,
        taken_back: NOT_KNOWN.to_owned(),
    }
}

/// The price of one type over the last days. Only this one is asked for, because the past of every type would be
/// thousands of questions, and only when the last answer is a few hours old.
pub fn list(
    providers: Providers,
    home: &Home,
    config: &Config,
    question: &Question,
    limit: Duration,
) -> Result<Prices, Refusal> {
    let accounts = meant(config, question.account.as_deref())?;
    let store = Store::open(home)?;
    let around = Around {
        providers,
        home,
        store: &store,
        now: (providers.clock)(home.root()).now(),
        asking: question.asking,
        limit,
    };
    let mut meant = Vec::new();
    for named in accounts {
        for region in regions(&around, &named, question)? {
            let of = Series {
                provider: named.1.provider.clone(),
                region,
                what: question.what.clone(),
                is_spot: question.capacity == Capacity::Spot,
            };
            meant.push((named.clone(), of));
        }
    }
    let problems = ask(&around, &meant)?;
    let mut prices = Vec::new();
    for (named, of) in meant {
        let past = history::past(&store, &of, seen_until(&around, &named, &of)?, around.now)?;
        // An account that never had this type is not one with an empty past.
        if past.since.is_some() {
            prices.push(view(&named, past));
        }
    }
    if prices.is_empty() {
        return Err(problems.into_iter().next().map_or_else(
            || {
                Refusal::new(
                    Cause::NotFound,
                    format!("No price of {} is known there", question.what),
                    "Look for its exact name: anyrig types --find <a part of it>",
                )
            },
            |one: PriceProblem| one.problem,
        ));
    }
    Ok(Prices {
        what: question.what.clone(),
        capacity: question.capacity,
        days: history::DAYS,
        prices,
        problems,
    })
}

/// The regions that a question means for this account. On a market that names none, each one where the price was
/// ever seen.
fn regions(
    around: &Around<'_>,
    named: &Named,
    question: &Question,
) -> Result<Vec<String>, Refusal> {
    let account = &named.1;
    let asked = question.region.as_ref().or(account.region.as_ref());
    if let Some(region) = asked.filter(|region| *region != ANY) {
        return Ok(vec![region.clone()]);
    }
    let all = around.store.series(&account.provider)?;
    let is_spot = question.capacity == Capacity::Spot;
    let its = all
        .into_iter()
        .filter(|one| one.what == question.what && one.is_spot == is_spot);
    Ok(its.map(|one| one.region).collect())
}

/// When the kept list with this price was last read.
fn seen_until(
    around: &Around<'_>,
    named: &Named,
    of: &Series,
) -> Result<Option<Timestamp>, Refusal> {
    let is_its = |key: &ListKey| {
        key.provider == named.1.provider
            && key.profile == named.1.profile
            && (key.region == of.region || key.region == ANY)
    };
    let lists = around.store.lists()?;
    let its = lists.into_iter().filter(|row| is_its(&row.key));
    Ok(its.filter_map(|row| row.as_of).max())
}

/// Asks each provider for the past, where it was not asked lately. One that has no past to tell is no problem.
fn ask(around: &Around<'_>, meant: &[(Named, Series)]) -> Result<Vec<PriceProblem>, Refusal> {
    let since = around.now - SignedDuration::from_hours(24 * i64::from(history::DAYS));
    let (mut asked, mut asks) = (Vec::new(), Vec::new());
    for (named, of) in meant {
        // The past of a provider is that of its Spot or market price. It keeps none of a fixed price.
        let last = around.store.past_asked_at(of)?;
        let is_new = last.is_some_and(|at| around.now.duration_since(at) < PAST_STAYS);
        let is_asked = match around.asking {
            Asking::WhenOld => !is_new,
            Asking::Always => true,
            Asking::Never => false,
        };
        if !of.is_spot || !is_asked {
            continue;
        }
        let (open, home) = (around.providers.open, around.home.clone());
        let (account, its) = (named.1.clone(), of.clone());
        let ask: Ask<Vec<PricePoint>> = Box::new(move || {
            let provider = open(&account.provider, &account.profile, home.root())?;
            run(async {
                match provider.market() {
                    Some(market) => {
                        let past = market.price_history(&its.region, &its.what, since);
                        Ok(past.await?)
                    }
                    None => Err(provider.cannot("tell old prices").into()),
                }
            })
        });
        let title = (around.providers.title)(&named.1.provider);
        asks.push((format!("{title} for account {}", named.0), ask));
        asked.push((named, of));
    }
    let mut problems = Vec::new();
    for ((named, of), answer) in asked.into_iter().zip(at_once(asks, around.limit)) {
        match answer {
            Ok(points) => history::keep(around.store, of, &points, around.now)?,
            Err(why) if is_unsupported(&why) => {}
            Err(problem) => problems.push(PriceProblem {
                account: named.0.clone(),
                problem,
            }),
        }
    }
    Ok(problems)
}

/// One letter for each day, from the lowest to the highest price. A day that nobody saw stays empty.
pub fn line(days: &[Option<Usd>]) -> String {
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let known = || days.iter().flatten().map(|price| price.micros());
    let (low, high) = (known().min().unwrap_or(0), known().max().unwrap_or(0));
    let block = |price: &Option<Usd>| {
        let Some(price) = price else { return ' ' };
        let above = u128::from(price.micros() - low) * 7;
        let at = above.checked_div(u128::from(high - low)).unwrap_or(0);
        BLOCKS[usize::try_from(at).unwrap_or(7).min(7)]
    };
    days.iter().map(block).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_that_nobody_saw_is_a_gap_in_the_line() {
        let usd = |micros| Some(Usd::from_micros(micros));
        assert_eq!(line(&[None, usd(10), usd(80), None, usd(45)]), " ▁█ ▄");
        assert_eq!(line(&[usd(5), usd(5)]), "▁▁");
        assert_eq!(line(&[None]), " ");
    }
}
