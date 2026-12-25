//! Which types of server the accounts can have, what each has and what it costs.

use std::time::Duration;

use anyrig_base::home::Home;
use anyrig_config::{Account, Config};
use anyrig_lifecycle::{Lifecycle, at_own_rates};
use anyrig_provider_contract::{Amount, Offer};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    server::Capacity,
    specs::Specs,
    units::{self, OwnPrice, Rate},
    words::span,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    Providers,
    ask::{Ask, at_once, within},
    need::Need,
    own::is_no_account,
    run,
    share::{Heard, Question, ask_once},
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
    pub price_per_hour: Usd,
    /// The price in words.
    pub price: String,
    pub specs: Specs,
    pub has: Has,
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

/// What to look for. What is left out matches everything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub account: Option<String>,
    /// Without one each account's own.
    pub region: Option<String>,
    pub capacity: Option<Capacity>,
    /// A part of the type's name.
    pub find: Option<String>,
    pub need: Option<Need>,
}

/// The types of all accounts that were asked, cheapest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Listing {
    pub types: Vec<Offered>,
    /// Each account that was asked, and what came of it. One without an answer has no types in the list.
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
    /// Why it is an old one, when the provider was asked and gave no new one.
    pub old: Option<String>,
    pub problem: Option<Refusal>,
}

impl Offered {
    pub(crate) fn of(account: &str, provider: &str, offer: Offer) -> Self {
        Self {
            account: account.to_owned(),
            provider: provider.to_owned(),
            region: offer.region,
            server_type: offer.server_type,
            capacity: offer.capacity,
            price_per_hour: offer.price_per_hour,
            price: match &offer.more.own_price {
                Some(Amount::Units {
                    name,
                    thousandths,
                    worth,
                }) => {
                    let own = OwnPrice {
                        unit: name.clone(),
                        thousandths_per_hour: *thousandths,
                        rate: worth.as_ref().map(|worth| Rate {
                            each: worth.each,
                            from: worth.from.clone(),
                            as_of: worth.as_of,
                        }),
                    };
                    units::price(offer.price_per_hour, Some(&own))
                }
                _ => units::price(offer.price_per_hour, None),
            },
            has: Has {
                cpus: offer.specs.cpus_text(),
                memory: offer.specs.memory_text(),
                gpus: offer.specs.gpus_text(),
                arch: offer.specs.arch_text(),
                all: offer.specs.text(),
            },
            specs: offer.specs,
        }
    }
}

/// The cheapest first, and always in the same order.
pub(crate) fn sort(types: &mut [Offered]) {
    types.sort_by(|a, b| {
        let key = |its: &Offered| (its.price_per_hour, its.capacity == Capacity::Spot);
        key(a)
            .cmp(&key(b))
            .then_with(|| a.server_type.cmp(&b.server_type))
            .then_with(|| a.account.cmp(&b.account))
    });
}

impl Filter {
    fn takes(&self, one: &Offered) -> bool {
        let name = one.server_type.to_lowercase();
        let need = self.need.as_ref();
        self.capacity.is_none_or(|its| its == one.capacity)
            && self
                .find
                .as_ref()
                .is_none_or(|part| name.contains(&part.to_lowercase()))
            && need.is_none_or(|need| need.fits(&one.specs, one.price_per_hour))
    }
}

/// Asks every account at once, and waits no longer than `limit` for any of them.
pub fn list(
    providers: Providers,
    home: &Home,
    config: &Config,
    filter: &Filter,
    limit: Duration,
) -> Result<Listing, Refusal> {
    if let Some(name) = &filter.account
        && !config.accounts.contains_key(name)
    {
        return Err(no_account(config, name));
    }
    let is_meant = |name: &String| filter.account.as_ref().is_none_or(|its| its == name);
    let accounts: Vec<_> = config
        .accounts
        .iter()
        .filter(|(name, _)| is_meant(name))
        .collect();
    if accounts.is_empty() {
        return Err(Refusal::new(
            Cause::Usage,
            "config.toml has no account yet, so there is nobody to ask",
            "Write a table [accounts.<name>] with provider, profile and region into it",
        ));
    }
    let asks = accounts.iter().map(|(name, account)| {
        let region = filter.region.clone().or_else(|| account.region.clone());
        let whom = format!(
            "{} for account {name}",
            (providers.title)(&account.provider)
        );
        let (home, account, name) = (home.clone(), (*account).clone(), (*name).clone());
        let config = config.clone();
        let ask: Ask<Heard<Vec<Offer>>> = Box::new(move || {
            let region = region.ok_or_else(|| {
                Refusal::new(
                    Cause::Usage,
                    format!("Account {name} has no region"),
                    format!("Give one with --region, or set accounts.{name}.region in config.toml"),
                )
            })?;
            offers(providers, (&home, &config), &account, &region, limit)
        });
        (whom, ask)
    });
    let answers = at_once(asks.collect(), limit);
    let now = (providers.clock)(home.root()).now();
    let (mut types, mut asked) = (Vec::new(), Vec::new());
    for ((name, account), answer) in accounts.into_iter().zip(answers) {
        let (offers, old, problem) = match answer {
            Ok(Heard { answer, old }) => (answer, old, None),
            Err(why) => (Vec::new(), None, Some(why)),
        };
        let as_of = offers.iter().map(|offer| offer.as_of).min();
        asked.push(Asked {
            account: name.clone(),
            provider: account.provider.clone(),
            region: filter.region.clone().or_else(|| account.region.clone()),
            types: offers.len(),
            as_of,
            age: as_of.map(|at| span(now.duration_since(at))),
            old,
            problem,
        });
        let offers = offers.into_iter();
        let its = offers.map(|offer| Offered::of(name, &account.provider, offer));
        types.extend(its.filter(|one| filter.takes(one)));
    }
    sort(&mut types);
    Ok(Listing { types, asked })
}

/// The list of one account in one region, for looking at. A start asks the provider itself. What is kept for the
/// next one who asks are the provider's own words, and each reads them with the rates of the config of now.
pub(crate) fn offers(
    providers: Providers,
    (home, config): (&Home, &Config),
    account: &Account,
    region: &str,
    limit: Duration,
) -> Result<Heard<Vec<Offer>>, Refusal> {
    let question = Question {
        list: "offers",
        provider: &account.provider,
        profile: &account.profile,
        region,
    };
    let mut heard = ask_once(home, question, || {
        let provider = providers.of(account, home)?;
        run(within(limit, provider.offers(region)))
    })?;
    at_own_rates(&mut heard.answer, config);
    Ok(heard)
}

pub(crate) fn no_account(config: &Config, name: &str) -> Refusal {
    if config.servers.contains_key(name) {
        return is_no_account(name);
    }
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

/// Where a need is looked for, and the request key that the start has.
pub struct Wish<'a> {
    pub need: &'a Need,
    pub region: &'a str,
    pub capacity: Capacity,
    pub key: Option<&'a str>,
}

/// The cheapest type that certainly has all of it. When the request key has a server already, and that one has
/// it too, it is that server's type, so that a request that comes again is the same request.
pub async fn cheapest(life: &Lifecycle<'_>, wish: Wish<'_>) -> Result<String, Refusal> {
    let mut offers = anyrig_lifecycle::offers(life.provider, wish.region, life.config).await?;
    let known = offers.len();
    offers.retain(|offer| {
        offer.capacity == wish.capacity && wish.need.fits(&offer.specs, offer.price_per_hour)
    });
    offers.sort_by(|a, b| {
        let by_price = a.price_per_hour.cmp(&b.price_per_hour);
        by_price.then_with(|| a.server_type.cmp(&b.server_type))
    });
    if let Some(key) = wish.key {
        let open = life.store.list(true)?.sound;
        let its = open.iter().filter(|record| record.requester == *life.node);
        let mut its = its.filter_map(|record| record.server());
        let its = its.find(|server| server.request.as_ref().is_some_and(|its| its.key == key));
        if let Some(server) = its
            && offers
                .iter()
                .any(|offer| offer.server_type == server.server_type)
        {
            return Ok(server.server_type.clone());
        }
    }
    let first = offers.into_iter().next();
    first.map(|offer| offer.server_type).ok_or_else(|| {
        let how = match wish.capacity {
            Capacity::OnDemand => "on demand",
            Capacity::Spot => "as spot",
        };
        Refusal::new(
            Cause::WrongRegion,
            format!(
                "None of the {known} offers in {} is certain to have {} {how}",
                wish.region,
                wish.need.text()
            ),
            "Ask for less, or look in another region: anyrig types --region <region>",
        )
    })
}
