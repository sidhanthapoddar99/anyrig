//! The order itself: what is left out, what each one costs, and which one is the best.

use std::{cmp::Ordering, collections::BTreeSet};

use anyrig_types::{money::Usd, server::Capacity};
use jiff::SignedDuration;

use super::{
    Candidate, Choice, Costs, Credit, Job, LeftOut, NoneFits, Out, Pick, Place, Why, World,
};

/// A rental counts for an hour at least, as the caps count it.
const LEAST: SignedDuration = SignedDuration::from_hours(1);

impl Costs {
    fn of(job: &Job, one: &Candidate) -> Self {
        let time = job.end.duration_since(job.start).max(LEAST);
        let least = one.least.unwrap_or(Usd::ZERO);
        // One that is too large to count becomes the largest there is, so that no cap lets it through.
        let whole = |price: Usd| {
            let cost = price.per_hour_for(time);
            cost.unwrap_or(Usd::from_micros(u64::MAX)).max(least)
        };
        let traffic = match (&one.place, job.traffic_out_gib) {
            // What an own server sends costs nothing here.
            (Place::Own { .. }, _) | (_, None) => Some(Usd::ZERO),
            (Place::Rented { .. }, Some(gib)) => one
                .traffic_out_per_gib
                .map(|each| Usd::from_micros(each.micros().saturating_mul(gib))),
        };
        let add =
            |cost: Usd, more: Usd| cost.checked_add(more).unwrap_or(Usd::from_micros(u64::MAX));
        let now = one.now_per_hour.unwrap_or(one.price_per_hour);
        Self {
            expected: traffic.map(|more| add(whole(now), more)),
            most: add(whole(one.price_per_hour), traffic.unwrap_or(Usd::ZERO)),
        }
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
    let lacks = !job.need.fits(&one.specs, one.price_per_hour);
    let ends = one.until.is_some_and(|until| until < job.end);
    let cap = match &one.place {
        Place::Own { .. } => None,
        Place::Rented { account, .. } => match world.rooms.get(account) {
            None => Some(Out::NoCap),
            Some(room) => (costs.most > room.left).then(|| Out::Cap {
                cap: room.cap.clone(),
                left: room.left,
            }),
        },
    };
    let all = [
        one.barred.clone(),
        lacks.then_some(Out::DoesNotFit),
        ends.then_some(Out::EndsTooSoon),
        cap,
    ];
    all.into_iter().flatten().min_by_key(Out::rank)
}

/// Whether the job asks for something like this at all. What was not asked for is not named as left out.
fn is_meant(job: &Job, one: &Candidate, account: Option<&str>) -> bool {
    match &one.place {
        Place::Own { .. } => account.is_none() && job.server_type.is_none(),
        Place::Rented {
            account: its,
            server_type,
            capacity,
            ..
        } => {
            account.is_none_or(|name| name == its)
                && job
                    .server_type
                    .as_ref()
                    .is_none_or(|name| name == server_type)
                && job.capacity.takes(*capacity)
        }
    }
}

/// The credit that pays all of it by itself, and of several the one that expires first. They are never added
/// up, because each has rules of its own.
fn credit(world: &World, job: &Job, one: &Candidate, costs: &Costs) -> Option<Credit> {
    let Place::Rented { account, .. } = &one.place else {
        return None;
    };
    // Without the price of the traffic nobody can say that a credit covers it.
    costs.expected?;
    let its = world.credits.iter().filter(|its| its.account == *account);
    its.filter(|its| its.covers(costs.most, job.end))
        .min_by(|a, b| a.expires.cmp(&b.expires).then_with(|| a.id.cmp(&b.id)))
        .cloned()
}

const fn group(pick: &Pick) -> u8 {
    match (&pick.candidate.place, &pick.paid_by) {
        (Place::Own { .. }, _) => 0,
        (Place::Rented { .. }, Some(_)) => 1,
        (Place::Rented { .. }, None) => 2,
    }
}

/// By name, so that the same world always gives the same answer.
fn by_name(a: &Candidate, b: &Candidate) -> Ordering {
    match (&a.place, &b.place) {
        (Place::Own { server: a, .. }, Place::Own { server: b, .. }) => a.cmp(b),
        (Place::Own { .. }, Place::Rented { .. }) => Ordering::Less,
        (Place::Rented { .. }, Place::Own { .. }) => Ordering::Greater,
        (
            Place::Rented {
                account: account_a,
                region: region_a,
                server_type: type_a,
                capacity: capacity_a,
                ..
            },
            Place::Rented {
                account: account_b,
                region: region_b,
                server_type: type_b,
                capacity: capacity_b,
                ..
            },
        ) => (account_a, region_a, type_a, is_spot(*capacity_a)).cmp(&(
            account_b,
            region_b,
            type_b,
            is_spot(*capacity_b),
        )),
    }
}

fn is_spot(capacity: Capacity) -> bool {
    capacity == Capacity::Spot
}

fn better(job: &Job, a: &Pick, b: &Pick) -> Ordering {
    let cost = |pick: &Pick| pick.costs.key();
    let expires = |pick: &Pick| pick.paid_by.as_ref().map(|its| its.expires);
    let free = |pick: &Pick| match &pick.candidate.place {
        Place::Own { free_cpus, .. } => free_cpus.unwrap_or(0),
        Place::Rented { .. } => 0,
    };
    let spot = |pick: &Pick| match &pick.candidate.place {
        Place::Own { .. } => false,
        Place::Rented { capacity, .. } => is_spot(*capacity),
    };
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
        .then_with(|| free(b).cmp(&free(a)))
        .then_with(|| spot(a).cmp(&spot(b)))
        .then_with(|| way(a).cmp(&way(b)))
        .then_with(|| by_name(&a.candidate, &b.candidate))
}

/// Whether both are the same machine to a person: the same own server, or the same type in one region of one
/// account.
fn is_same(a: &Candidate, b: &Candidate) -> bool {
    match (&a.place, &b.place) {
        (Place::Own { server: a, .. }, Place::Own { server: b, .. }) => a == b,
        (
            Place::Rented {
                account: account_a,
                region: region_a,
                server_type: type_a,
                ..
            },
            Place::Rented {
                account: account_b,
                region: region_b,
                server_type: type_b,
                ..
            },
        ) => account_a == account_b && region_a == region_b && type_a == type_b,
        _ => false,
    }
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
                paid_by: credit(world, job, one, &costs),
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

/// The best place for this job, or why there is none.
pub fn choose(job: &Job, world: &World) -> Result<Choice, NoneFits> {
    let named = job.account.as_ref();
    let (picks, left_out) = sorted(job, world, named.map(|its| its.account.as_str()));
    let Some(chosen) = picks.first().cloned() else {
        // The list is by cost already, so of several that are as close the cheapest is taken.
        let mut closest: Option<&LeftOut> = None;
        for one in &left_out {
            if closest.is_none_or(|best| one.out.closeness() > best.out.closeness()) {
                closest = Some(one);
            }
        }
        return Err(NoneFits {
            closest: closest.cloned(),
            left_out,
        });
    };
    let mut others = picks.iter();
    let next = others.find(|pick| !is_same(&pick.candidate, &chosen.candidate));
    let credits: BTreeSet<_> = picks
        .iter()
        .filter_map(|pick| pick.paid_by.as_ref())
        .map(|its| (&its.account, &its.id))
        .collect();
    let why = match (&chosen.candidate.place, &chosen.paid_by) {
        _ if named.is_some() => Why::Named,
        (Place::Own { .. }, _) => Why::OwnServer,
        (_, Some(_)) if credits.len() > 1 => Why::CreditExpiresFirst,
        (_, Some(_)) => Why::Credit,
        (_, None) if next.is_none() => Why::OnlyOne,
        (_, None) => Why::Cheapest,
    };
    let otherwise = named.and_then(|_| {
        let first = sorted(job, world, None).0.into_iter().next();
        first.filter(|first| !is_same(&first.candidate, &chosen.candidate))
    });
    let (mut accounts, mut places) = (BTreeSet::new(), BTreeSet::new());
    for pick in &picks {
        if let Place::Rented {
            account, region, ..
        } = &pick.candidate.place
        {
            accounts.insert(account);
            places.insert((account, region));
        }
    }
    Ok(Choice {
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
