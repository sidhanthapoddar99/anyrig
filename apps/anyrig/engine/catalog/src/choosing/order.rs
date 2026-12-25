//! The order itself: what is left out, what each one costs, and which one is the best.

use std::{cmp::Ordering, collections::BTreeSet};

use anyrig_types::{money::Usd, server::Sends};
use jiff::SignedDuration;

use super::{Candidate, Choice, Costs, Credit, Job, LeftOut, NoneFits, Out, Pick, Why, World};

/// A rental counts for an hour at least, as the caps count it.
const LEAST: SignedDuration = SignedDuration::from_hours(1);
/// One that is too large to count becomes this, so that no cap lets it through.
const ENDLESS: Usd = Usd::from_micros(u64::MAX);

impl Costs {
    fn of(job: &Job, one: &Candidate) -> Self {
        let time = job.end.duration_since(job.start).max(LEAST);
        let servers = u64::from(job.servers.max(1));
        let all = |each: Usd| Usd::from_micros(each.micros().saturating_mul(servers));
        let least = one.least.unwrap_or(Usd::ZERO);
        let hours = |price: Usd| all(price.per_hour_for(time).unwrap_or(ENDLESS).max(least));
        let add = |cost: Usd, more: Usd| cost.checked_add(more).unwrap_or(ENDLESS);
        let each = one.traffic_out_per_gib;
        let traffic = match job.traffic_out_gib {
            None => Some(Usd::ZERO),
            Some(gib) => each.map(|each| Usd::from_micros(each.micros().saturating_mul(gib))),
        };
        let from = (one.place.provider.as_str(), one.place.region.as_str());
        let traffic = traffic.zip(Sends::cost(&job.sends, from, each));
        let traffic = traffic.map(|(said, saves)| all(add(said, saves)));
        let Some(price) = one.price_per_hour else {
            return Self {
                expected: None,
                most: ENDLESS,
            };
        };
        let now = match one.paid_for(job) {
            // The hours are on the bill already, whether something runs there or not.
            Some(_) => Some(Usd::ZERO),
            // A price that nobody knows never makes a Spot server the cheapest.
            None if one.is_spot() => one.now_per_hour.map(|now| hours(now.min(price))),
            None => Some(hours(one.now_per_hour.unwrap_or(price))),
        };
        Self {
            expected: now.zip(traffic).map(|(now, more)| add(now, more)),
            most: add(hours(price), traffic.unwrap_or(Usd::ZERO)),
        }
    }

    /// The most that as many servers can cost as will do. Every server of a job costs the same.
    fn least_of(&self, job: &Job) -> Usd {
        let servers = u64::from(job.servers.max(1));
        let least = u64::from(job.at_least.clamp(1, job.servers.max(1)));
        if least == servers {
            return self.most;
        }
        Usd::from_micros((self.most.micros() / servers).saturating_mul(least))
    }

    /// One whose cost nobody knows comes last, and among those the lower most first.
    fn key(&self) -> (bool, Usd, Usd) {
        (
            self.expected.is_none(),
            self.expected.unwrap_or_default(),
            self.most,
        )
    }
}

/// The first reason in the order of [`Out`].
fn out(job: &Job, world: &World, one: &Candidate, costs: &Costs) -> Option<Out> {
    let lacks = !job.fits(one);
    let ends = one.until.is_some_and(|until| until < job.end);
    let few = one.most_servers.filter(|most| job.at_least > *most);
    let quota = one.quota.as_ref();
    let quota = quota.filter(|its| its.fits < u64::from(job.at_least.max(1)));
    let cap = match world.rooms.get(&one.place.account) {
        None => Some(Out::NoCap),
        Some(room) => (costs.least_of(job) > room.left).then(|| Out::Cap {
            cap: room.cap.clone(),
            left: room.left,
        }),
    };
    let all = [
        one.barred.clone(),
        lacks.then_some(Out::DoesNotFit),
        one.price_per_hour.is_none().then_some(Out::NoPrice),
        ends.then_some(Out::EndsTooSoon),
        few.map(Out::OnlySoMany),
        quota.cloned().map(Out::QuotaFull),
        cap,
    ];
    all.into_iter().flatten().min_by_key(Out::rank)
}

/// Whether the job asks for something like this at all. What was not asked for is not named as left out.
fn is_meant(job: &Job, one: &Candidate, account: Option<&str>) -> bool {
    let place = &one.place;
    account.is_none_or(|name| name == place.account)
        && job
            .server_type
            .as_ref()
            .is_none_or(|name| *name == place.server_type)
        && job.capacity.takes(place.capacity)
}

/// The credit that pays all of it by itself, and of several the one that expires first. They are never added
/// up, because each has rules of its own.
fn credit(world: &World, job: &Job, one: &Candidate, costs: &Costs) -> Option<Credit> {
    // Without the price of the traffic nobody can say that a credit covers it. A Spot server without its price of
    // this moment gets none either, because a credit would put it before the ones that are known.
    costs.expected?;
    let its = world.credits.iter();
    let its = its.filter(|its| its.account == one.place.account);
    its.filter(|its| its.covers(costs.most, job.end))
        .min_by(|a, b| a.expires.cmp(&b.expires).then_with(|| a.id.cmp(&b.id)))
        .cloned()
}

/// What costs nothing more, then what a credit pays, then the rest.
const fn group(pick: &Pick) -> u8 {
    match (&pick.paid, &pick.paid_by) {
        (Some(_), _) => 0,
        (None, Some(_)) => 1,
        (None, None) => 2,
    }
}

/// By name, so that the same world always gives the same answer.
fn by_name(a: &Candidate, b: &Candidate) -> Ordering {
    let name = |one: &Candidate| {
        let place = one.place.clone();
        let is_spot = one.is_spot();
        (place.account, place.region, place.server_type, is_spot)
    };
    name(a).cmp(&name(b))
}

fn better(job: &Job, a: &Pick, b: &Pick) -> Ordering {
    let cost = |pick: &Pick| pick.costs.key();
    let expires = |pick: &Pick| pick.paid_by.as_ref().map(|its| its.expires);
    let way = |pick: &Pick| {
        let one = &pick.candidate;
        if job.is_near {
            (one.distance_km.is_none(), one.distance_km.unwrap_or(0))
        } else {
            (!one.is_home_region, 0)
        }
    };
    group(a)
        .cmp(&group(b))
        .then_with(|| expires(a).cmp(&expires(b)))
        .then_with(|| cost(a).cmp(&cost(b)))
        .then_with(|| a.candidate.is_spot().cmp(&b.candidate.is_spot()))
        .then_with(|| way(a).cmp(&way(b)))
        .then_with(|| by_name(&a.candidate, &b.candidate))
}

/// Whether both are the same machine to a person: the same type in one region of one account.
fn is_same(a: &Candidate, b: &Candidate) -> bool {
    let (a, b) = (&a.place, &b.place);
    a.account == b.account && a.region == b.region && a.server_type == b.server_type
}

/// Those that can run it, the best first, and those that cannot.
fn sorted(job: &Job, world: &World, account: Option<&str>) -> (Vec<Pick>, Vec<LeftOut>) {
    let (mut picks, mut left_out) = (Vec::new(), Vec::new());
    let meant = world.candidates.iter();
    for one in meant.filter(|one| is_meant(job, one, account)) {
        let costs = Costs::of(job, one);
        match out(job, world, one, &costs) {
            Some(out) => left_out.push(LeftOut {
                candidate: one.clone(),
                costs,
                out,
            }),
            None => picks.push(Pick {
                // Of what is paid for already a credit pays nothing.
                paid_by: credit(world, job, one, &costs).filter(|_| one.paid_for(job).is_none()),
                paid: one.paid_for(job).cloned(),
                candidate: one.clone(),
                costs,
            }),
        }
    }
    picks.sort_by(|a, b| better(job, a, b));
    left_out.sort_by(|a, b| {
        let by_cost = a.costs.key().cmp(&b.costs.key());
        by_cost.then_with(|| by_name(&a.candidate, &b.candidate))
    });
    (picks, left_out)
}

/// The one that it takes the least to let run after all. The list is by cost already, so of several that are as
/// close the cheapest is taken.
fn closest(left_out: &[LeftOut]) -> Option<LeftOut> {
    let mut closest: Option<&LeftOut> = None;
    for one in left_out {
        if closest.is_none_or(|best| one.out.closeness() > best.out.closeness()) {
            closest = Some(one);
        }
    }
    closest.cloned()
}

/// The best place for this job, or why there is none.
pub fn choose(job: &Job, world: &World) -> Result<Choice, NoneFits> {
    let named = job.account.as_ref();
    let (picks, left_out) = sorted(job, world, named.map(|its| its.account.as_str()));
    let Some(chosen) = picks.first().cloned() else {
        return Err(NoneFits {
            closest: closest(&left_out).map(Box::new),
            left_out,
        });
    };
    let mut others = picks.iter();
    let next = others.find(|pick| !is_same(&pick.candidate, &chosen.candidate));
    // The first of those on demand is the best of them.
    let falls_back = chosen.candidate.is_spot()
        && picks
            .iter()
            .find(|pick| !pick.candidate.is_spot())
            .is_some_and(|pick| is_same(&pick.candidate, &chosen.candidate));
    let credits: BTreeSet<_> = picks
        .iter()
        .filter_map(|pick| pick.paid_by.as_ref())
        .map(|its| (&its.account, &its.id))
        .collect();
    let why = match (&chosen.paid, &chosen.paid_by) {
        (Some(_), _) => Why::PaidAlready,
        _ if named.is_some() => Why::Named,
        (_, Some(_)) if credits.len() > 1 => Why::CreditExpiresFirst,
        (_, Some(_)) => Why::Credit,
        (_, None) if next.is_none() => Why::OnlyOne,
        (_, None) => Why::Cheapest,
    };
    let otherwise = named.and_then(|_| {
        let first = sorted(job, world, None).0.into_iter().next();
        first.filter(|first| !is_same(&first.candidate, &chosen.candidate))
    });
    let places = picks.iter().map(|pick| &pick.candidate.place);
    let accounts: BTreeSet<_> = places.clone().map(|its| &its.account).collect();
    let places: BTreeSet<_> = places.map(|its| (&its.account, &its.region)).collect();
    Ok(Choice {
        falls_back,
        next: next.cloned(),
        in_many_regions: places.len() > accounts.len(),
        chosen,
        why,
        otherwise,
        left_out,
    })
}

#[cfg(test)]
#[path = "cases.rs"]
mod cases;
