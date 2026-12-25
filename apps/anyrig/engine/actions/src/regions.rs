//! Where the accounts can rent, and what is known of the types there.

use std::time::Duration;

use anyrig_base::home::Home;
use anyrig_catalog::regions as kept;
use anyrig_config::Config;
use anyrig_store::{
    Store,
    catalog::{ListKey, OfferRow, RegionRow},
};
use anyrig_types::{cause::Refusal, money::Usd, words::span};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    Providers,
    lists::{Around, Asking, Named, meant, read},
    types::{Offered, cheapest},
};

/// How long one account may take to name its regions. All of them are asked at the same time.
pub const LIMIT: Duration = Duration::from_secs(45);

/// What a list says that nobody ever asked for.
pub const NOT_ASKED: &str = "not asked yet";

/// The regions of all accounts, and which account named none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Regions {
    pub regions: Vec<RegionView>,
    pub asked: Vec<AskedRegions>,
}

/// One region, as one account may use it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RegionView {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    pub name: String,
    /// Such as `Frankfurt`.
    pub place: Option<String>,
    /// Two letters.
    pub country: Option<String>,
    /// Nothing when the provider does not say whether the account may use it.
    pub is_on: Option<bool>,
    /// The same in words.
    pub on: String,
    /// The account's own region in the config.
    pub is_home: bool,
    /// How many types its list has. Nothing when nobody ever asked for the list.
    pub types: Option<usize>,
    /// The same in words.
    pub types_text: String,
    pub cheapest_gpu: Option<CheapGpu>,
    /// The same in words, also when there is none.
    pub cheapest_gpu_text: String,
    /// How old the list of its types is, in words.
    pub age: Option<String>,
}

/// The cheapest type of a region that certainly has a GPU.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CheapGpu {
    pub server_type: String,
    pub gpus: String,
    pub price_per_hour: Usd,
    pub price: String,
}

/// What came of the question to one account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct AskedRegions {
    pub account: String,
    pub provider: String,
    pub regions: usize,
    #[schemars(with = "Option<String>")]
    pub as_of: Option<Timestamp>,
    pub age: Option<String>,
    pub problem: Option<Refusal>,
}

const fn on(is_on: Option<bool>) -> &'static str {
    match is_on {
        Some(true) => "yes",
        Some(false) => "no",
        None => "not known",
    }
}

fn view(around: &Around<'_>, named: &Named, row: RegionRow) -> Result<RegionView, Refusal> {
    let (name, account) = named;
    let key = ListKey {
        provider: account.provider.clone(),
        profile: account.profile.clone(),
        region: row.name.clone(),
    };
    let list = read(around.store, around.config, &key)?;
    let as_of = list.as_ref().and_then(|list| list.row.as_of);
    let offers = list.filter(|_| as_of.is_some()).map(|list| list.offers);
    let has_gpu = |one: &&OfferRow| one.specs.gpus.as_ref().is_some_and(|gpus| gpus.count > 0);
    let gpu = offers.as_ref().and_then(|offers| {
        let its = cheapest(offers.iter().filter(has_gpu))?.clone();
        let its = Offered::kept(name, &account.provider, its, None);
        Some(CheapGpu {
            price_per_hour: its.price_now()?,
            price: its.price,
            gpus: its.has.gpus,
            server_type: its.server_type,
        })
    });
    let types = offers.as_ref().map(Vec::len);
    Ok(RegionView {
        account: name.clone(),
        provider: account.provider.clone(),
        is_home: account.region.as_ref() == Some(&row.name),
        name: row.name,
        place: row.place,
        country: row.country,
        is_on: row.is_on,
        on: on(row.is_on).to_owned(),
        types,
        types_text: types.map_or_else(|| NOT_ASKED.to_owned(), |count| count.to_string()),
        cheapest_gpu_text: match (&gpu, types) {
            (Some(gpu), _) => format!("{}, {}", gpu.gpus, gpu.price),
            (None, Some(_)) => "none".to_owned(),
            (None, None) => NOT_ASKED.to_owned(),
        },
        cheapest_gpu: gpu,
        age: as_of.map(|at| span(around.now.duration_since(at))),
    })
}

/// The regions of the accounts, each account's own one first. What the types of a region are comes from the kept
/// list alone, because a question for every region would be hundreds of pages.
pub fn list(
    providers: Providers,
    home: &Home,
    config: &Config,
    account: Option<&str>,
    asking: Asking,
    limit: Duration,
) -> Result<Regions, Refusal> {
    let accounts = meant(config, account)?;
    let store = Store::open(home)?;
    let around = Around {
        providers,
        home,
        config,
        store: &store,
        now: (providers.clock)(home.root()).now(),
        asking,
        limit,
    };
    let answers = around.regions(&accounts)?;
    let mut all = Regions {
        regions: Vec::new(),
        asked: Vec::new(),
    };
    for (named, answer) in accounts.iter().zip(answers) {
        let (rows, problem) = match answer {
            Ok(rows) => (rows, None),
            Err(why) => (Vec::new(), Some(why)),
        };
        let as_of = rows.iter().map(|one| one.as_of).min();
        all.asked.push(AskedRegions {
            account: named.0.clone(),
            provider: named.1.provider.clone(),
            regions: rows.len(),
            as_of,
            age: as_of.map(|at| span(around.now.duration_since(at))),
            problem,
        });
        let mut views = rows
            .into_iter()
            .map(|row| view(&around, named, row))
            .collect::<Result<Vec<_>, _>>()?;
        views.sort_by(|a, b| {
            let key = |one: &RegionView| (!one.is_home, one.is_on == Some(false));
            key(a).cmp(&key(b)).then_with(|| a.name.cmp(&b.name))
        });
        all.regions.extend(views);
    }
    Ok(all)
}

/// The nearest region where a kept list of this account has a type that fits, how far it is, and the cheapest one
/// there. It asks nobody, so it knows only the regions that somebody looked into.
pub(crate) fn nearest_with(
    around: &Around<'_>,
    named: &Named,
    from: &str,
    fits: impl Fn(&OfferRow) -> bool,
) -> Result<Option<(String, Option<u32>, OfferRow)>, Refusal> {
    let account = &named.1;
    let rows = around.store.regions(&account.provider, &account.profile)?;
    let mut found = Vec::new();
    for list in around.store.lists()? {
        let key = list.key;
        if key.provider != account.provider || key.profile != account.profile {
            continue;
        }
        let offers = read(around.store, around.config, &key)?;
        let offers = offers.map(|list| list.offers).unwrap_or_default();
        if let Some(best) = cheapest(offers.iter().filter(|one| fits(one))) {
            found.push((key.region, best.clone()));
        }
    }
    let has = |one: &RegionRow| found.iter().any(|(region, _)| *region == one.name);
    let Some((region, km)) = kept::nearest(&rows, from, has) else {
        return Ok(None);
    };
    let name = region.name.clone();
    let best = found.into_iter().find(|(region, _)| *region == name);
    Ok(best.map(|(region, offer)| (region, km, offer)))
}
