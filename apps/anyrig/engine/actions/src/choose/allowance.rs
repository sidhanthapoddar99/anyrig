//! What the accounts themselves say of the machines that could run a job: whether their quotas have room, and whether
//! they pay for a free place already. It decides about money, so it is asked at the moment of the choice.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use anyrig_catalog::choosing::{Allowed, Candidate, Job, Paid as Free, Quota};
use anyrig_types::{cause::Refusal, server::Capacity};

use crate::{
    Engine, Providers,
    ask::{Ask, at_once},
    beforehand::{asked_for, running},
    lists::{Asking, LANES, Named},
    quota::{self, Room, room_for},
    reserved::{self, Covered, Paid},
    share::{Heard, fresh},
    whose::Place,
};

/// A choice does not wait longer for this. Without an answer the provider decides at the start.
const LIMIT: Duration = Duration::from_secs(15);

type Told<T> = Result<Option<Heard<T>>, Refusal>;

/// What one login says of one region.
struct Said {
    region: String,
    quotas: Told<quota::Told>,
    /// Nothing when nobody had to ask.
    paid: Option<Told<reserved::Told>>,
}

/// What to ask. An answer about the quotas may be a minute old, and a refusal needs a new one.
#[derive(Clone, Copy)]
struct What {
    is_new: bool,
    paid: bool,
}

/// Puts the quotas and the free places beside each candidate that has what the job needs, and says what could not be
/// found out.
pub(super) fn look(
    engine: &Engine,
    job: &Job,
    asking: Asking,
    accounts: &[Named],
    candidates: &mut [Candidate],
) -> Result<Vec<String>, Refusal> {
    if asking == Asking::Never {
        return Ok(vec![
            "Nobody was asked whether the quotas have room and what is paid for already."
                .to_owned(),
        ]);
    }
    let mut notes = BTreeSet::new();
    // A server that the provider may take back gets no place that is paid for already.
    let paid = job.capacity != Allowed::Only(Capacity::Spot);
    let mut what = What {
        is_new: false,
        paid,
    };
    let mut places = places(job, accounts, candidates);
    while !places.is_empty() {
        let mut again = Vec::new();
        for (named, all) in ask(engine, &places, what) {
            for said in all {
                let place = (named, said.region.clone());
                if put(
                    engine,
                    job,
                    named,
                    said,
                    candidates,
                    what.is_new,
                    &mut notes,
                )? {
                    again.push(place);
                }
            }
        }
        if what.is_new {
            break;
        }
        // An old answer said that there is no room, and since then a server may have ended.
        what = What {
            is_new: true,
            paid: false,
        };
        places = group(again);
    }
    Ok(notes.into_iter().collect())
}

type Places<'a> = Vec<(&'a Named, Vec<String>)>;

fn group(all: Vec<(&Named, String)>) -> Places<'_> {
    let mut places: Places<'_> = Vec::new();
    for (named, region) in all {
        match places.iter_mut().find(|(its, _)| its.0 == named.0) {
            Some((_, regions)) => regions.push(region),
            None => places.push((named, vec![region])),
        }
    }
    places
}

/// Where something could run the job. Nobody is asked about any other place.
fn places<'a>(job: &Job, accounts: &'a [Named], candidates: &[Candidate]) -> Places<'a> {
    let mut all = BTreeSet::new();
    for one in candidates.iter().filter(|one| one.could_run(job)) {
        all.insert((&one.place.account, &one.place.region));
    }
    let its = all.into_iter().filter_map(|(account, region)| {
        let named = accounts.iter().find(|(name, _)| name == account)?;
        Some((named, region.clone()))
    });
    group(its.collect())
}

/// Asks all of them at once, and one account never gets more than a few questions together.
fn ask<'a>(engine: &Engine, places: &Places<'a>, what: What) -> Vec<(&'a Named, Vec<Said>)> {
    let (mut asked, mut asks) = (Vec::new(), Vec::new());
    for (named, regions) in places {
        let mut lanes = vec![Vec::new(); LANES.min(regions.len())];
        for (at, region) in regions.iter().enumerate() {
            let lane = at % lanes.len().max(1);
            lanes[lane].push(region.clone());
        }
        for lane in lanes {
            asked.push((*named, lane.clone()));
            let (providers, home) = (engine.providers, engine.home.clone());
            let named = (*named).clone();
            let whom = format!("The provider of account {}", named.0);
            let ask: Ask<Vec<Said>> =
                Box::new(move || ask_lane(providers, &home, &named, lane, what));
            asks.push((whom, ask));
        }
    }
    let answers = at_once(asks, LIMIT).into_iter().zip(asked);
    let all = answers.map(|(answer, (named, regions))| {
        let said = answer.unwrap_or_else(|why| {
            let silent = regions.into_iter().map(|region| Said {
                region,
                quotas: Err(why.clone()),
                paid: what.paid.then(|| Err(why.clone())),
            });
            silent.collect()
        });
        (named, said)
    });
    all.collect()
}

fn ask_lane(
    providers: Providers,
    home: &anyrig_base::home::Home,
    (_, account): &Named,
    regions: Vec<String>,
    what: What,
) -> Result<Vec<Said>, Refusal> {
    let provider = providers.of(account, home)?;
    let clock = (providers.clock)(home.root());
    let all = regions.into_iter().map(|region| {
        let place = Place {
            home,
            provider: &*provider,
            profile: &account.profile,
            region: &region,
            clock: &*clock,
            fresh: if what.is_new {
                Duration::ZERO
            } else {
                fresh(quota::LIST)
            },
        };
        let quotas = quota::of(&place, LIMIT);
        // Others take the free places too, so the answer that somebody else got a while ago is not good enough.
        let paid = what.paid.then(|| {
            let now = Place {
                fresh: Duration::ZERO,
                ..place
            };
            reserved::of(&now, LIMIT)
        });
        Said {
            quotas,
            paid,
            region: region.clone(),
        }
    });
    Ok(all.collect())
}

/// Puts one answer beside the candidates there. It gives back whether an old answer has no room for one of them, and
/// then the provider has to be asked anew.
fn put(
    engine: &Engine,
    job: &Job,
    named: &Named,
    said: Said,
    candidates: &mut [Candidate],
    is_new: bool,
    notes: &mut BTreeSet<String>,
) -> Result<bool, Refusal> {
    let (name, account) = named;
    let provider = engine.providers.of(account, &engine.home)?;
    let place = Place {
        home: &engine.home,
        provider: &*provider,
        profile: &account.profile,
        region: &said.region,
        clock: engine.clock(),
        fresh: Duration::ZERO,
    };
    let is_there = |one: &Candidate| one.place.account == *name && one.place.region == said.region;
    let mut held = BTreeMap::new();
    match said.paid {
        Some(Ok(Some(heard))) => {
            let paid = Paid::heard(&engine.store, &place, heard)?;
            let its = candidates.iter_mut().filter(|one| is_there(one));
            for one in its.filter(|one| one.place.capacity == Capacity::OnDemand) {
                let cover = paid.covers(&one.place.server_type, job.servers.max(1));
                held.insert(one.place.server_type.clone(), cover.held);
                let by = cover.by.filter(|_| cover.covered == Covered::Yes);
                one.paid = by.map(|by| Free {
                    kind: by.kind.clone(),
                    id: by.id.clone(),
                    places: cover.places,
                });
            }
        }
        Some(Err(why)) => {
            notes.insert(format!(
                "What {name} has paid for already is not known: {}",
                why.message
            ));
        }
        Some(Ok(None)) | None => {}
    }
    let told = match said.quotas {
        Ok(Some(heard)) => heard.answer,
        Ok(None) => return Ok(false),
        Err(why) => {
            notes.insert(format!(
                "The quotas of {name} are not known, so the provider decides: {}",
                why.message
            ));
            return Ok(false);
        }
    };
    // The provider's answer cannot have these.
    let started = asked_for(&engine.store, &place, |record, _| {
        record.created_at > told.at
    })?;
    let there: Vec<_> = candidates.iter().filter(|one| is_there(one)).collect();
    let started = running(&started, |server_type, capacity| {
        let its = there
            .iter()
            .find(|one| one.place.server_type == server_type && one.place.capacity == capacity);
        its.map(|one| one.specs.clone()).unwrap_or_default()
    });
    let mut again = false;
    for one in candidates.iter_mut().filter(|one| is_there(one)) {
        let of = (
            one.place.server_type.as_str(),
            &one.specs,
            one.place.capacity,
        );
        let room = room_for(&told.quotas, of, job.at_least.max(1).into(), &started);
        let Room::Full { quota, fits, .. } = room else {
            continue;
        };
        // The provider counts a machine that the account holds as used, before a server is in it.
        let held = match one.place.capacity {
            Capacity::OnDemand => held.get(&one.place.server_type).copied().unwrap_or(0),
            Capacity::Spot => 0,
        };
        let fits = fits.saturating_add(held.into());
        if fits >= job.at_least.max(1).into() {
            continue;
        }
        if !told.is_new {
            again |= one.could_run(job);
            continue;
        }
        one.quota = Some(Quota {
            name: quota.name.clone(),
            fits,
        });
    }
    // Somebody else asked at the same moment again, so this one is left to the provider.
    Ok(again && !is_new)
}
