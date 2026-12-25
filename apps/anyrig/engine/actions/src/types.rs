//! Which types of server the accounts can have, what each has and what it costs.
//!
//! Each list is kept with its age, so a second search asks nobody and works without a network. A start never
//! takes its price from here: it asks the provider.

use std::time::Duration;

use anyrig_base::home::Home;
use anyrig_catalog::{history::price_now, lists, need::Need};
use anyrig_config::Config;
use anyrig_provider_contract::Offer;
use anyrig_store::{Store, catalog::OfferRow};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    server::Capacity,
    specs::Specs,
    words::{plain, price, span},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Providers,
    lists::{Around, Asking, Got, meant},
    places::{self, Far, Looking},
};

/// How long one account may take. A price list has many pages, and all accounts are asked at the same time.
pub const LIMIT: Duration = Duration::from_secs(90);

/// A type of server that an account can have in a region.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Offered {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    /// The most that an hour can cost. This is what a cap sets aside.
    pub price_per_hour: Usd,
    /// What an hour costs at this moment, where the provider says that it is another amount.
    pub now_per_hour: Option<Usd>,
    /// The price in words. Both stand there when they differ.
    pub price: String,
    pub specs: Specs,
    pub has: Has,
    /// What a GiB to the internet costs. Nothing when the provider did not say it.
    pub traffic_out_per_gib: Option<Usd>,
    /// When the host ends it, whatever runs on it. Only an offer of a market has one.
    #[schemars(with = "Option<String>")]
    pub until: Option<Timestamp>,
    /// What the provider says of a stranger's machine.
    pub host: Option<String>,
    /// What an hour still costs after the server's own end, until anyrig deletes it.
    pub after_end_per_hour: Option<Usd>,
    /// How far its region is from the one that the search named, in kilometres.
    pub distance_km: Option<u32>,
    /// How old its price is, in words, when it is too old to trust.
    pub old: Option<String>,
}

/// What a type has, in words. What nobody knows says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Has {
    pub cpus: String,
    pub memory: String,
    pub gpus: String,
    pub arch: String,
    /// All of it in one line.
    pub all: String,
}

/// What comes first in a list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SortBy {
    /// The lowest price of this moment.
    #[default]
    Price,
    /// The lowest price for each GPU. A type without one comes last.
    GpuPrice,
    /// The most memory.
    Memory,
    /// The nearest region.
    Distance,
}

/// What to look for. What is left out matches everything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub account: Option<String>,
    /// Without one each account's own. The word `any` means every region that is on.
    pub regions: Vec<String>,
    /// Look in the regions around this one.
    pub near: Option<String>,
    pub capacity: Option<Capacity>,
    /// A part of the type's name.
    pub find: Option<String>,
    pub need: Option<Need>,
    pub sort: SortBy,
    pub asking: Asking,
}

/// The types of all accounts that were asked, in the order of the search.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Listing {
    pub types: Vec<Offered>,
    /// Each account and region, and what came of it. One without an answer has no types in the list, or old ones.
    pub asked: Vec<Asked>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Asked {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    pub region: Option<String>,
    /// How many types its provider named, before anything was filtered out.
    pub types: usize,
    /// When the provider said so. Lists are kept for a while.
    #[schemars(with = "Option<String>")]
    pub as_of: Option<Timestamp>,
    /// How old the list is, in words.
    pub age: Option<String>,
    /// Whether the list still says what the provider would say now.
    pub is_fresh: bool,
    pub problem: Option<Refusal>,
    /// What else to know of this list, such as that nobody could tell which of its types are near.
    pub note: Option<String>,
}

impl Offered {
    /// An offer as its provider says it at this moment.
    pub(crate) fn of(account: &str, provider: &str, offer: Offer) -> Self {
        Self::kept(account, provider, lists::row(offer), None)
    }

    pub(crate) fn kept(
        account: &str,
        provider: &str,
        row: OfferRow,
        distance_km: Option<u32>,
    ) -> Self {
        let now = row.now.filter(|now| *now != row.price);
        Self {
            account: account.to_owned(),
            provider: provider.to_owned(),
            region: row.region,
            server_type: row.server_type,
            capacity: row.capacity,
            price_per_hour: row.price,
            now_per_hour: now,
            price: match now {
                Some(now) => format!("{} now, {} set aside", price(now), price(row.price)),
                None => price(row.price),
            },
            has: Has {
                cpus: row.specs.cpus_text(),
                memory: row.specs.memory_text(),
                gpus: row.specs.gpus_text(),
                arch: row.specs.arch_text(),
                all: row.specs.text(),
            },
            specs: row.specs,
            traffic_out_per_gib: row.traffic_out,
            until: row.until,
            host: row.host,
            after_end_per_hour: row.after_end,
            distance_km,
            old: None,
        }
    }

    /// Whose machine it is, and what still bills after its end, where there is something to say of the two.
    pub fn also(&self) -> String {
        let after = self.after_end_per_hour;
        let after = after.map(|after| format!("{} after its end", price(after)));
        let host = self.host.as_deref().map(plain);
        host.into_iter().chain(after).collect::<Vec<_>>().join(", ")
    }

    /// What a person pays for an hour at this moment.
    pub fn price_now(&self) -> Usd {
        self.now_per_hour.unwrap_or(self.price_per_hour)
    }
}

/// The one order of every list of types. After the chosen key come the price of this moment, on demand before
/// Spot, the way to go, the type, the region and the account, so the same types always stand in the same order.
pub(crate) fn sort(types: &mut [Offered], by: SortBy) {
    type Key = (bool, u128);
    let first = |one: &Offered| -> Key {
        let gpus = one.specs.gpus.as_ref().map_or(0, |gpus| gpus.count);
        match by {
            SortBy::Price => (false, 0),
            // In millionths of a millionth, so that two prices are never one by rounding.
            SortBy::GpuPrice => {
                let micros = u128::from(one.price_now().micros()) * 1_000_000;
                (gpus == 0, micros.checked_div(u128::from(gpus)).unwrap_or(0))
            }
            SortBy::Memory => {
                let mib = one.specs.memory_mib;
                (mib.is_none(), u128::from(u64::MAX - mib.unwrap_or(0)))
            }
            SortBy::Distance => (
                one.distance_km.is_none(),
                u128::from(one.distance_km.unwrap_or(0)),
            ),
        }
    };
    let price = |one: &Offered| (one.price_now(), one.capacity == Capacity::Spot);
    let way = |one: &Offered| (one.distance_km.is_none(), one.distance_km);
    types.sort_by(|a, b| {
        first(a)
            .cmp(&first(b))
            .then_with(|| price(a).cmp(&price(b)))
            .then_with(|| way(a).cmp(&way(b)))
            .then_with(|| a.server_type.cmp(&b.server_type))
            .then_with(|| a.region.cmp(&b.region))
            .then_with(|| a.account.cmp(&b.account))
    });
}

impl Filter {
    fn takes(&self, one: &OfferRow) -> bool {
        self.capacity.is_none_or(|its| its == one.capacity)
            && self.find.as_ref().is_none_or(|part| {
                let name = one.server_type.to_lowercase();
                name.contains(&part.to_lowercase())
            })
            && self
                .need
                .as_ref()
                .is_none_or(|need| need.fits(&one.specs, one.price))
    }
}

impl Asked {
    pub(crate) fn of(got: &Got, now: Timestamp) -> Self {
        let as_of = got.list.as_ref().and_then(|list| list.row.as_of);
        Self {
            account: got.account.clone(),
            provider: got.provider.clone(),
            region: got.region.clone(),
            types: got.list.as_ref().map_or(0, |list| list.offers.len()),
            as_of,
            age: as_of.map(|at| span(now.duration_since(at))),
            is_fresh: got.is_fresh,
            problem: got.problem.clone(),
            note: None,
        }
    }
}

/// The types of the accounts. It asks those whose list is old, all at once, and waits no longer than `limit` for
/// any of them. One that fails keeps its old list, with its age.
pub fn list(
    providers: Providers,
    home: &Home,
    config: &Config,
    filter: &Filter,
    limit: Duration,
) -> Result<Listing, Refusal> {
    let accounts = meant(config, filter.account.as_deref())?;
    if filter.sort == SortBy::Distance && filter.near.is_none() {
        return Err(Refusal::new(
            Cause::Usage,
            "A list by distance needs a region to count from",
            "Name it with --near <region>",
        ));
    }
    let store = Store::open(home)?;
    let around = Around {
        providers,
        home,
        store: &store,
        now: (providers.clock)(home.root()).now(),
        asking: filter.asking,
        limit,
    };
    let near = filter.near.as_deref();
    let looking = Looking::of(&around, config, accounts, &filter.regions, near)?;
    let got = around.lists(&looking.wanted)?;
    let far = Far::of(&around, near)?;
    let (mut types, mut asked) = (Vec::new(), looking.not_asked);
    for one in got {
        let is_anywhere = looking.anywhere.contains(&one.account);
        let its = Asked {
            note: is_anywhere.then(|| places::is_anywhere(&one.account)),
            ..Asked::of(&one, around.now)
        };
        let old = its.age.clone().filter(|_| !its.is_fresh);
        asked.push(its);
        let offers = one.list.map(|list| list.offers).unwrap_or_default();
        for row in offers.into_iter().filter(|row| filter.takes(row)) {
            let km = far.km(&one.provider, &row.region);
            let offered = Offered::kept(&one.account, &one.provider, row, km);
            types.push(Offered {
                old: old.clone(),
                ..offered
            });
        }
    }
    sort(&mut types, filter.sort);
    Ok(Listing { types, asked })
}

pub(crate) fn no_account(config: &Config, name: &str) -> Refusal {
    let names: Vec<_> = config.accounts.keys().map(String::as_str).collect();
    Refusal::new(
        Cause::Usage,
        format!("config.toml has no account called {name}"),
        if names.is_empty() {
            "Write a table [accounts.<name>] with provider, profile and region into it".to_owned()
        } else {
            format!("Use one of: {}", names.join(", "))
        },
    )
}

/// The cheapest of these at this moment.
pub(crate) fn cheapest<'a>(offers: impl Iterator<Item = &'a OfferRow>) -> Option<&'a OfferRow> {
    offers.min_by(|a, b| {
        let by_price = price_now(a).cmp(&price_now(b));
        by_price.then_with(|| a.server_type.cmp(&b.server_type))
    })
}

#[cfg(test)]
mod tests {
    use anyrig_types::specs::Gpus;

    use super::*;

    fn one(name: &str, cents: u64, now: Option<u64>, cards: u32) -> Offered {
        let usd = |cents: u64| Usd::from_micros(cents * 10_000);
        let row = OfferRow {
            region: "here".to_owned(),
            server_type: name.to_owned(),
            capacity: if now.is_some() {
                Capacity::Spot
            } else {
                Capacity::OnDemand
            },
            price: usd(cents),
            now: now.map(usd),
            specs: Specs {
                gpus: Some(Gpus {
                    count: cards,
                    ..Gpus::NONE
                }),
                ..Specs::default()
            },
            traffic_out: None,
            least: None,
            after_end: None,
            until: None,
            host: None,
            as_of: Timestamp::UNIX_EPOCH,
        };
        Offered::kept("a", "p", row, None)
    }

    #[test]
    fn a_list_goes_by_the_price_of_the_moment_and_shows_what_is_set_aside() {
        let mut all = [
            one("b", 30, None, 1),
            one("a", 40, Some(15), 0),
            one("c", 80, None, 4),
        ];
        sort(&mut all, SortBy::Price);
        let names = |all: &[Offered]| {
            let names = all.iter().map(|one| one.server_type.clone());
            names.collect::<Vec<_>>()
        };
        assert_eq!(names(&all), ["a", "b", "c"]);
        assert_eq!(all[0].price, "$0.15/h now, $0.40/h set aside");
        sort(&mut all, SortBy::GpuPrice);
        assert_eq!(names(&all), ["c", "b", "a"]);
    }
}
