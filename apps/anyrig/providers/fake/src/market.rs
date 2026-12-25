//! What the fake cloud offers where, what that cost over the last month, what the account may have and what it has paid
//! for already.

use anyrig_provider_contract::{
    Beside, Failure, FailureKind, Market, More, Notice, Offer, PricePoint, Provider, Quota, Region,
    Reservation,
};
use anyrig_types::{money::Usd, server::Capacity};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use crate::{ELSEWHERE, Fake, OFF, Operation, REGION, cloud::Cloud, types};

/// How many times a day the Spot price changes.
const CHANGES: i64 = 4;
/// The largest disk that a server gets, in GiB.
const LARGEST: u32 = 1000;

/// This much of a price, in percent.
const fn share(price: Usd, percent: u64) -> Usd {
    Usd::from_micros(price.micros() / 100 * percent)
}

/// A Spot price at this time: from 40 to 52 percent of the fixed one, the same for everybody who asks.
fn spot(price: Usd, at: Timestamp) -> Usd {
    let change = at.as_second().div_euclid(86_400 / CHANGES);
    let step = u64::try_from(change.rem_euclid(5)).unwrap_or(0);
    share(price, 40 + 3 * step)
}

/// What an hour of a Spot server costs now, where the same one on demand costs this. It is a third of that all the
/// time, and only the wide cloud lets it change.
pub(crate) fn now(cloud: &Cloud, price: Usd) -> Usd {
    if cloud.is_wide {
        spot(price, cloud.now)
    } else {
        Usd::from_micros(price.micros() / 3)
    }
}

/// Everything that can be rented in this region now.
pub(crate) fn offers(cloud: &Cloud, region: &str, is_dearer: bool) -> Vec<Offer> {
    offers_with(cloud, region, is_dearer, types::USUAL_GIB)
}

/// The same with a disk of at least this many GiB. It has none above [`LARGEST`].
pub(crate) fn offers_with(cloud: &Cloud, region: &str, is_dearer: bool, gib: u32) -> Vec<Offer> {
    let has_it = region == REGION || region == ELSEWHERE && cloud.is_wide;
    if !has_it || gib > LARGEST {
        return Vec::new();
    }
    let times = if is_dearer { 2 } else { 1 };
    let mut all = Vec::new();
    let all_types = types::all(cloud.rents_more).into_iter();
    for kind in all_types.filter(|kind| !cloud.is_taken(kind.name)) {
        let price = kind.price.micros() + types::more_disk(gib).micros();
        let price = Usd::from_micros(price * times);
        let on_demand = Offer {
            server_type: kind.name.to_owned(),
            region: region.to_owned(),
            capacity: Capacity::OnDemand,
            price_per_hour: price,
            specs: kind.specs,
            as_of: cloud.now,
            more: cloud.more(price.micros()),
        };
        let its = &on_demand;
        if cloud.is_wide || cloud.spot.is_rented {
            // The fixed price is the most that a Spot server can cost here, as it is at a real provider.
            all.push(Offer {
                capacity: Capacity::Spot,
                more: More {
                    now_per_hour: Some(now(cloud, price)),
                    ..its.more.clone()
                },
                ..its.clone()
            });
        }
        if cloud.is_wide && its.specs.gpus.as_ref().is_some_and(|gpus| gpus.count > 0) {
            all.push(Offer {
                server_type: format!("host-7-{}", its.server_type),
                price_per_hour: share(price, 70),
                more: More {
                    until: Some(cloud.now + SignedDuration::from_hours(30)),
                    host: Some("a stranger's machine, 99% reliable".to_owned()),
                    ..cloud.more(share(price, 70).micros())
                },
                ..its.clone()
            });
        }
        all.push(on_demand);
    }
    all
}

fn region(name: &str, place: &str, country: &str, at: (i32, i32)) -> Region {
    Region {
        name: name.to_owned(),
        place: Some(place.to_owned()),
        country: Some(country.to_owned()),
        at: Some(at),
        is_on: Some(name != OFF),
    }
}

/// Refuses a region that it does not have.
fn known(region: &str) -> Result<(), Failure> {
    if [REGION, ELSEWHERE].contains(&region) {
        return Ok(());
    }
    let what = format!("fake: there is no region {region}");
    Err(Failure::new(FailureKind::WrongRegion, what))
}

#[async_trait]
impl Market for Fake {
    async fn regions(&self) -> Result<Vec<Region>, Failure> {
        let all = || {
            vec![
                region(REGION, "Oslo", "NO", (59_913, 10_739)),
                region(ELSEWHERE, "Stockholm", "SE", (59_329, 18_069)),
                region(OFF, "Sydney", "AU", (-33_869, 151_209)),
            ]
        };
        self.call(Operation::Regions, |_, _| all()).await
    }

    async fn quotas(&self, region: &str) -> Result<Vec<Quota>, Failure> {
        known(region)?;
        self.call(Operation::Quotas, |cloud, _| cloud.quotas())
            .await?
    }

    async fn reservations(&self, region: &str) -> Result<Vec<Reservation>, Failure> {
        known(region)?;
        self.call(Operation::Reservations, |cloud, _| cloud.reservations())
            .await?
    }

    /// Only what a GiB to the internet costs, and only once a test has said it.
    async fn beside(&self, region: &str) -> Result<Beside, Failure> {
        known(region)?;
        let traffic = self.with(|cloud| cloud.beside.map(|(_, traffic)| traffic));
        let traffic = traffic.ok_or_else(|| self.cannot("say what traffic costs"))?;
        self.call(Operation::Prices, |_, _| Beside {
            traffic_out: vec![(0, traffic)],
            ..Beside::default()
        })
        .await
    }

    async fn price_history(
        &self,
        region: &str,
        server_type: &str,
        since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        if !self.with(|cloud| cloud.is_wide) {
            return Err(self.cannot("say what a server cost before"));
        }
        let past = self.call(Operation::Prices, |cloud, _| {
            let all = offers(cloud, region, cloud.is_dearer);
            let mut its = all.iter().filter(|one| one.server_type == server_type);
            let Some(price) = its.find(|one| one.capacity == Capacity::Spot) else {
                return Vec::new();
            };
            let step = 86_400 / CHANGES;
            let first = since.as_second().div_euclid(step);
            let last = cloud.now.as_second().div_euclid(step);
            let times = (first..=last).filter_map(|at| Timestamp::from_second(at * step).ok());
            let point = |at: Timestamp| {
                let lowest = spot(price.price_per_hour, at);
                PricePoint {
                    at,
                    lowest,
                    highest: share(lowest, 105),
                }
            };
            times.filter(|at| *at >= since).map(point).collect()
        });
        past.await
    }

    async fn notice(&self, _id: &str) -> Result<Notice, Failure> {
        Err(self.cannot("say whether it takes a server back"))
    }
}
