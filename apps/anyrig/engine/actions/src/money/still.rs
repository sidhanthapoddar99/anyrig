//! What costs money on the accounts although no server runs.

use std::{collections::BTreeMap, time::Duration};

use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_money::{Price, StillBilling, Thing, price_of, still_billing as add_up};
use anyrig_provider_contract::{Beside, FailureKind};
use anyrig_types::cause::{Cause, Refusal};

use crate::{
    Providers,
    ask::{Ask, at_once},
    everything::{self, Held, Kind},
    run,
};

/// Asks every account for all that it holds, and for the prices of what is no server. It only looks.
pub fn still_billing(
    providers: Providers,
    home: &Home,
    config: &Config,
    only: Option<&str>,
    limit: Duration,
) -> Result<StillBilling, Refusal> {
    let holdings = everything::list(providers, home, config, only, limit)?;
    // Only a region that holds something without a price is asked for its prices.
    let mut wanted = Vec::new();
    for its in &holdings {
        for region in &its.regions {
            let is_open = |one: &&Held| {
                one.region == *region && kind(one.kind).is_some() && one.price_per_hour.is_none()
            };
            if its.things.iter().any(|one| is_open(&one)) {
                wanted.push((its.account.clone(), region.clone()));
            }
        }
    }
    let asks = wanted.iter().map(|(name, region)| {
        let account = config.accounts[name].clone();
        let title = (providers.title)(&account.provider);
        let whom = format!("{title} for the prices of account {name} in {region}");
        let (home, region) = (home.clone(), region.clone());
        let ask: Ask<Beside> = Box::new(move || {
            let provider = (providers.open)(&account.provider, &account.profile, home.root())?;
            let Some(market) = provider.market() else {
                return Ok(Beside::default());
            };
            match run(async { Ok::<_, Refusal>(market.beside(&region).await) })? {
                Ok(list) => Ok(list),
                // It has no such list. The things then stand there without a price, which says it all.
                Err(why) if why.kind == FailureKind::Unsupported => Ok(Beside::default()),
                Err(why) => Err(why.into()),
            }
        });
        (whom, ask)
    });
    let answers = at_once(asks.collect(), limit);
    let mut problems = Vec::new();
    let mut lists = BTreeMap::new();
    for (whom, answer) in wanted.into_iter().zip(answers) {
        match answer {
            Ok(list) => {
                lists.insert(whom, list);
            }
            Err(why) => problems.push(why),
        }
    }
    let (mut things, mut looked_in, mut not_seen) = (Vec::new(), Vec::new(), Vec::new());
    for its in holdings {
        looked_in.extend(its.looked_in());
        if let Some(why) = &its.problem {
            not_seen.push(its.not_seen());
            // A provider that has nothing beside its servers to list is no failure of the network.
            if why.cause != Cause::Unsupported || its.things.is_empty() {
                problems.push(why.clone());
            }
        }
        for one in its.things {
            let list = lists.get(&(its.account.clone(), one.region.clone()));
            things.extend(thing(&its.account, one, list));
        }
    }
    add_up(things, looked_in, not_seen, problems)
}

/// What the price of such a thing goes by. A server has its own pages, and a group costs nothing by itself.
const fn kind(kind: Kind) -> Option<Price> {
    match kind {
        Kind::Disk => Some(Price::Disk),
        Kind::Address => Some(Price::Address),
        Kind::Snapshot => Some(Price::Snapshot),
        Kind::Image => Some(Price::Image),
        Kind::Bucket => Some(Price::Bucket),
        Kind::Server | Kind::Group => None,
    }
}

fn thing(account: &str, one: Held, list: Option<&Beside>) -> Option<Thing> {
    let price = kind(one.kind)?;
    let own = one.price_per_hour;
    let listed = list.and_then(|list| price_of(price, one.bytes, list));
    Some(Thing {
        kind: one.kind.word().to_owned(),
        id: one.id,
        name: one.name,
        account: account.to_owned(),
        region: one.region,
        whose: one.whose_text,
        project: one.project,
        state: one.state,
        since: one.started_at,
        bytes: one.bytes,
        size: None,
        per_hour: own.or(listed),
        per_month: None,
        // A snapshot bills only the blocks that changed, so the size of its disk is the most it can be.
        at_most: price == Price::Snapshot && own.is_none(),
        says: String::new(),
    })
}
