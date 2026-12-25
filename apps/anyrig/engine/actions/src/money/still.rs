//! What costs money although no server runs. It is one list of two sources: what this computer keeps, by its own
//! records, and what the accounts show beside it. Each thing stands there once.

use std::{collections::BTreeSet, time::Duration};

use anyrig_base::home::Home;
use anyrig_caps::{Book, KeptMoney, ListPrice};
use anyrig_config::Config;
use anyrig_money::{Looked, StillBilling, Thing, still_billing as add_up};
use anyrig_provider_contract::FailureKind;
use anyrig_storage::{Lasting, list_price};
use anyrig_types::{
    cause::{Cause, Refusal},
    kept::What,
};

use super::at_desk;
use crate::{
    Providers,
    ask::{Ask, at_once},
    everything::{self, Held, Holding, Kind, Whose},
    run,
};

/// One that this computer does not keep, so only the provider's own list can say its price.
struct Other {
    thing: Thing,
    what: Lasting,
    /// What the provider itself said that it costs.
    price: Option<ListPrice>,
}

/// Asks every account for all that it holds, and for the prices of what is no server and not kept by this computer.
/// It only looks.
pub fn still_billing(
    providers: Providers,
    home: &Home,
    config: &Config,
    only: Option<&str>,
    limit: Duration,
) -> Result<StillBilling, Refusal> {
    let holdings = everything::list(providers, home, config, only, limit)?;
    let mut looked = Looked::default();
    for its in &holdings {
        looked.looked_in.extend(its.looked_in());
        if let Some(why) = &its.problem {
            looked.not_seen.push(its.not_seen());
            // A provider that has nothing beside its servers to list is no failure of the network.
            if why.cause != Cause::Unsupported || its.things.is_empty() {
                looked.problems.push(why.clone());
            }
        }
    }
    let (mut things, mut others) = at_desk(providers, home, config, |_, _, book| {
        looked.may_miss = book.may_miss_open_kept();
        Ok((ours(book, &holdings, only)?, others(book, &holdings)))
    })?;
    let problems = &mut looked.problems;
    problems.extend(ask_prices(providers, home, config, &mut others, limit));
    for one in others {
        let costs = one.price.map(|price| price.costs(one.thing.bytes));
        things.push(one.thing.priced(costs.transpose()?.flatten()));
    }
    add_up(things, looked)
}

/// What this computer keeps, by its records, because the caps count that too. One that no list of the provider
/// shows goes on counting until the provider says that it is gone.
fn ours(book: &Book<'_>, holdings: &[Holding], only: Option<&str>) -> Result<Vec<Thing>, Refusal> {
    let open = book.kept.iter().filter(|one| one.record.is_open());
    let open = open.filter(|one| only.is_none_or(|only| one.account == Some(only)));
    open.map(|one| {
        let (record, kept) = (one.record, one.kept);
        let mut seen = holdings.iter().flat_map(|its| &its.things);
        let seen = seen.find(|its| is_it(one, its));
        let word = kept.state.word();
        let state = seen.map_or_else(
            || format!("{word} by the record here, and no list of the provider shows it"),
            |its| its.state.clone(),
        );
        let account = one.account.unwrap_or(&record.account.profile);
        let thing = Thing {
            kind: kept.what.word().to_owned(),
            id: kept.provider_id.clone(),
            record: Some(record.id.clone()),
            name: Some(record.name.clone()),
            account: account.to_owned(),
            region: kept.region.clone(),
            whose: Whose::Ours.word().to_owned(),
            project: record.project.clone(),
            state,
            since: Some(kept.made_at.unwrap_or(record.created_at)),
            bytes: Some(kept.counts_as()),
            at_most: one.is_at_most(),
            says: Whose::Ours.means().to_owned(),
            ..Thing::default()
        };
        Ok(thing.priced(Some(one.running()?)))
    })
    .collect()
}

/// Whether the provider shows exactly this one, and no part of it.
fn is_it(one: &KeptMoney<'_>, seen: &Held) -> bool {
    one.kept.provider_id.as_ref() == Some(&seen.id)
}

/// The rest of what the accounts show and what is no server. What an open server of this computer holds is left out,
/// because that server counts at its full price until it is gone, also while it is stopped. So is a part of what this
/// computer keeps, such as the snapshot below an image.
fn others(book: &Book<'_>, holdings: &[Holding]) -> Vec<Other> {
    let mut out = Vec::new();
    // Two accounts of the config can open the same account of the provider.
    let mut known = BTreeSet::new();
    for its in holdings {
        for one in &its.things {
            let Some(what) = lasting(one.kind) else {
                continue;
            };
            let mut servers = book.servers.iter().filter(|its| its.record.is_open());
            let is_held = one.whose == Whose::Ours
                && servers.any(|its| Some(&its.record.id) == one.server.as_ref());
            let is_kept = book.kept.iter().any(|kept| {
                kept.record.is_open()
                    && kept.record.account.provider == its.provider
                    && (is_it(kept, one) || kept.kept.parts.contains(&one.id))
            });
            if is_held || is_kept || !known.insert((&its.provider, one.kind.word(), &one.id)) {
                continue;
            }
            out.push(Other {
                thing: thing(&its.account, one),
                what,
                price: one.price_per_hour.map(ListPrice::Hour),
            });
        }
    }
    out
}

/// A server has its own pages, and a group costs nothing by itself.
const fn lasting(kind: Kind) -> Option<Lasting> {
    match kind {
        Kind::Disk => Some(Lasting::Disk),
        Kind::Address => Some(Lasting::Address),
        Kind::Snapshot => Some(Lasting::Kept(What::Snapshot)),
        Kind::Image => Some(Lasting::Kept(What::Image)),
        Kind::Bucket => Some(Lasting::Kept(What::Bucket)),
        Kind::Server | Kind::Group => None,
    }
}

fn thing(account: &str, one: &Held) -> Thing {
    Thing {
        kind: one.kind.word().to_owned(),
        id: Some(one.id.clone()),
        name: one.name.clone(),
        account: account.to_owned(),
        region: one.region.clone(),
        whose: one.whose_text.clone(),
        project: one.project.clone(),
        state: one.state.clone(),
        since: one.started_at,
        bytes: one.bytes,
        // Both bill only the blocks that changed, so the size of the disk is the most it can be.
        at_most: matches!(one.kind, Kind::Snapshot | Kind::Image) && one.price_per_hour.is_none(),
        says: one.whose.means().to_owned(),
        ..Thing::default()
    }
}

/// Fills in the prices that are not known yet, and gives back why some of them stay so. Each region is asked once
/// for each kind, and only where something of that kind stands.
fn ask_prices(
    providers: Providers,
    home: &Home,
    config: &Config,
    others: &mut [Other],
    limit: Duration,
) -> Vec<Refusal> {
    let mut wanted: Vec<(String, String, Lasting)> = Vec::new();
    for one in others.iter().filter(|one| one.price.is_none()) {
        let its = (
            one.thing.account.clone(),
            one.thing.region.clone(),
            one.what,
        );
        if !wanted.contains(&its) {
            wanted.push(its);
        }
    }
    let asks = wanted.iter().map(|(name, region, what)| {
        let account = config.accounts[name].clone();
        let title = (providers.title)(&account.provider);
        let whom = format!("{title} for the prices of account {name} in {region}");
        let (home, region, what) = (home.clone(), region.clone(), *what);
        let ask: Ask<Option<ListPrice>> = Box::new(move || {
            let provider = providers.of(&account, &home)?;
            let price = async { Ok::<_, Refusal>(list_price(&*provider, what, &region).await) };
            match run(price)? {
                // It has no such list. The things then stand there without a price, which says it all.
                Err(why) if why.kind == FailureKind::Unsupported => Ok(None),
                price => Ok(price?),
            }
        });
        (whom, ask)
    });
    let answers = at_once(asks.collect(), limit);
    let mut problems: Vec<Refusal> = Vec::new();
    for ((name, region, what), answer) in wanted.iter().zip(answers) {
        match answer {
            Ok(price) => {
                let its = others.iter_mut().filter(|one| {
                    one.price.is_none()
                        && (&one.thing.account, &one.thing.region, one.what)
                            == (name, region, *what)
                });
                its.for_each(|one| one.price = price);
            }
            // One provider gives the same reason for each kind.
            Err(why) if problems.contains(&why) => {}
            Err(why) => problems.push(why),
        }
    }
    problems
}
