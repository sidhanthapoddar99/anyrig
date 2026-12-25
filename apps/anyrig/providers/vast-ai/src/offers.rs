//! The offers. Vast.ai is a market: a price and a machine are there only as long as the offer is, so no list is
//! kept, and one type of server is exactly one offer. Then nothing dearer can ever be taken in silence.

use anyrig_provider_contract::{Failure, FailureKind, More, Offer};
use anyrig_types::{
    money::Usd,
    server::Capacity,
    specs::{Arch, Gpus, Specs},
};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Map, Value, json};

use crate::{
    call::{BETWEEN, Caller, SEARCH},
    floor::{self, Floor, SPARE},
    money,
    refused::{Refused, unreadable},
};

/// The disk of every rental, in GB. It cannot grow later, and at the hosts seen it costs about a cent in an hour.
pub(crate) const DISK: u32 = 32;
/// Vast.ai shows a sample and never all, however many are asked for.
const MOST: u32 = 1000;
/// The region that is every country.
pub(crate) const ANY: &str = "any";

/// One offer that is above the floor.
#[derive(Clone, Debug)]
pub(crate) struct Listed {
    pub(crate) number: u64,
    pub(crate) offer: Offer,
    /// How long its owner leaves the machine there.
    pub(crate) lasts: SignedDuration,
    /// The bid that wins right now, for the whole machine and without the disk.
    pub(crate) bid: Option<f64>,
}

/// A country by its two letters, or nothing for every one.
pub(crate) fn country(region: &str) -> Result<Option<&str>, Failure> {
    if region == ANY {
        return Ok(None);
    }
    if region.len() == 2 && region.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Ok(Some(region));
    }
    let why = format!("{region:?} is no region of Vast.ai");
    Err(Failure::new(FailureKind::WrongRegion, why)
        .with_fix("Give a country by its two letters, such as US, or any for every country"))
}

/// The number of the offer that a type names. The words before it are only for people.
pub(crate) fn number(server_type: &str) -> Result<u64, Failure> {
    let (before, number) = server_type.rsplit_once('-').unwrap_or_default();
    let is_plain = number.bytes().all(|byte| byte.is_ascii_digit()) && !before.is_empty();
    let number = number.parse().ok().filter(|_| is_plain);
    number.ok_or_else(|| {
        let why = format!("{server_type:?} names no offer of Vast.ai");
        Failure::new(FailureKind::NoCapacity, why).with_fix("Look for one: anyrig types vast-ai")
    })
}

/// Such as `1x-rtx-4090-64356375`.
fn server_type(offer: &Value, number: u64) -> Option<String> {
    let name = offer["gpu_name"].as_str()?.to_ascii_lowercase();
    let plain = name.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    Some(format!("{}x-{plain}-{number}", offer["num_gpus"].as_u64()?))
}

/// The two letters behind the last comma, as in `Maryland, US`.
pub(crate) fn country_of(offer: &Value) -> Option<&str> {
    let place = offer["geolocation"].as_str()?;
    let country = place.rsplit(',').next()?.trim();
    (country.len() == 2 && country.bytes().all(|byte| byte.is_ascii_uppercase())).then_some(country)
}

fn specs(offer: &Value) -> Specs {
    let whole = |name: &str| offer[name].as_f64().filter(|number| *number >= 1.0);
    // The share of this offer, and not of the whole machine. A part of a CPU does not count.
    let cpus = whole("cpu_cores_effective").map(|cpus| cpus as u32);
    // Vast.ai calls them MB, and its numbers are those of `nvidia-smi` and of Linux, which count in MiB.
    let memory = |name: &str| whole(name).map(|mib| mib as u64);
    let count = offer["num_gpus"].as_u64();
    let count = count.and_then(|count| u32::try_from(count).ok());
    Specs {
        cpus,
        memory_mib: memory("cpu_ram"),
        gpus: count.map(|count| Gpus {
            count,
            model: offer["gpu_name"].as_str().map(str::to_owned),
            memory_mib: memory("gpu_ram"),
        }),
        arch: offer["cpu_arch"].as_str().and_then(Arch::named),
    }
}

/// Nothing when it lacks what a start needs. An offer without a price is none.
fn listed(offer: &Value, capacity: Capacity, now: Timestamp) -> Option<Listed> {
    let number = offer["ask_contract_id"].as_u64().or(offer["id"].as_u64())?;
    let lasts = offer["duration"].as_f64().filter(|lasts| *lasts > 0.0)?;
    let lasts = SignedDuration::from_secs(lasts as i64);
    Some(Listed {
        number,
        lasts,
        bid: offer["min_bid"].as_f64(),
        offer: Offer {
            server_type: server_type(offer, number)?,
            region: country_of(offer)?.to_owned(),
            capacity,
            // The cards and the disk. The traffic is not in it.
            price_per_hour: money::price(&offer["search"]["totalHour"])?,
            specs: specs(offer),
            as_of: now,
            more: More {
                traffic_out_per_gib: floor::traffic(offer),
                until: now.checked_add(lasts).ok(),
                host: Some(floor::host(offer)),
                most_servers: Some(1),
                ..More::default()
            },
        },
    })
}

fn kind(capacity: Capacity) -> &'static str {
    match capacity {
        Capacity::OnDemand => "on-demand",
        Capacity::Spot => "bid",
    }
}

impl Caller {
    /// The offers of a country right now, on demand and as Spot, the cheapest first.
    pub(crate) async fn offers(&self, floor: Floor, region: &str) -> Result<Vec<Offer>, Failure> {
        let country = country(region)?;
        let mut all = self.offered(floor, Capacity::OnDemand, country).await?;
        self.clock.sleep(BETWEEN).await;
        all.extend(self.offered(floor, Capacity::Spot, country).await?);
        // The region that was asked for, because `any` is one of its own and a start has to find it again.
        Ok(all
            .into_iter()
            .map(|one| Offer {
                region: region.to_owned(),
                ..one.offer
            })
            .collect())
    }

    pub(crate) async fn offered(
        &self,
        floor: Floor,
        capacity: Capacity,
        country: Option<&str>,
    ) -> Result<Vec<Listed>, Refused> {
        // An hour is the shortest rental.
        let mut filters = floor.filters(SignedDuration::from_hours(1) + SPARE);
        if let Some(country) = country {
            filters.insert("geolocation".to_owned(), json!({ "in": [country] }));
        }
        let found = self.search(capacity, filters, DISK).await?;
        let now = self.clock.now();
        let mut all: Vec<Listed> = Vec::new();
        for one in &found {
            if floor.flaw(one).is_some() {
                continue;
            }
            let Some(one) = listed(one, capacity, now) else {
                continue;
            };
            let is_there = country.is_none_or(|country| one.offer.region == country);
            if is_there && !all.iter().any(|known| known.number == one.number) {
                all.push(one);
            }
        }
        Ok(all)
    }

    /// Exactly this offer as it is now, with a disk of this size. A refusal says which rule it fails, so it is
    /// asked for without the filters.
    pub(crate) async fn offer(
        &self,
        floor: Floor,
        capacity: Capacity,
        number: u64,
        disk: u32,
    ) -> Result<Listed, Failure> {
        let gone = |why: &str| {
            let why = format!("Offer {number} of Vast.ai cannot be taken: {why}");
            Failure::new(FailureKind::NoCapacity, why).with_fix("Look again: anyrig types vast-ai")
        };
        // The filter `id` finds nothing, although it is documented.
        let mut filters = Map::new();
        filters.insert("ask_contract_id".to_owned(), json!({ "eq": number }));
        let found = self.search(capacity, filters, disk).await?;
        let [one] = found.as_slice() else {
            return Err(gone("it is gone"));
        };
        if one["rented"] == Value::Bool(true) || one["rentable"] == Value::Bool(false) {
            return Err(gone("somebody else has it"));
        }
        if let Some(why) = floor.flaw(one) {
            return Err(gone(why));
        }
        let one = listed(one, capacity, self.clock.now());
        let one = one.ok_or_else(|| gone("it does not say its price or how long it lasts"))?;
        if one.number != number {
            return Err(unreadable(SEARCH.what, "it is about another offer").into());
        }
        Ok(one)
    }

    async fn search(
        &self,
        capacity: Capacity,
        mut body: Map<String, Value>,
        disk: u32,
    ) -> Result<Vec<Value>, Refused> {
        body.insert("type".to_owned(), json!(kind(capacity)));
        body.insert("limit".to_owned(), json!(MOST));
        body.insert("allocated_storage".to_owned(), json!(disk));
        body.insert("order".to_owned(), json!([["dph_total", "asc"]]));
        let body = Value::Object(body);
        let mut answer = self.ask(SEARCH, "/api/v0/bundles/", Some(&body)).await?;
        match answer["offers"].take() {
            Value::Array(all) => Ok(all),
            _ => Err(unreadable(SEARCH.what, "it has no offers in it")),
        }
    }
}

/// Refuses an offer that costs more than what was agreed to.
pub(crate) fn not_dearer(one: &Listed, most: Usd) -> Result<(), Failure> {
    let price = one.offer.price_per_hour;
    if price <= most {
        return Ok(());
    }
    let why = format!(
        "Offer {} of Vast.ai costs {price} an hour now, and {most} was agreed to",
        one.number
    );
    Err(Failure::new(FailureKind::NoCapacity, why).with_fix("Look again: anyrig types vast-ai"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::floor::tests::offer;

    fn now() -> Timestamp {
        Timestamp::from_second(1_767_225_600).expect("a time")
    }

    #[test]
    fn a_type_is_one_offer_and_leads_back_to_it() {
        let one = listed(&offer(), Capacity::OnDemand, now()).expect("listed");
        assert_eq!(one.offer.server_type, "1x-rtx-4090-64356375");
        assert_eq!(number(&one.offer.server_type), Ok(64_356_375));
        assert_eq!(one.offer.region, "US");
        assert_eq!(one.offer.price_per_hour, Usd::from_micros(350_100));
        assert_eq!(one.offer.specs.cpus, Some(6));
        for wrong in ["1x-rtx-4090-", "abc", "", "-5", "1x-rtx-+5", "12345"] {
            assert!(number(wrong).is_err(), "{wrong}");
        }
    }

    /// A price that is not said would start something of which nobody knows the cost.
    #[test]
    fn an_offer_without_a_price_or_an_end_is_none() {
        for price in [json!(null), json!(0), json!(-1), json!("0.3"), json!({})] {
            let mut one = offer();
            one["search"]["totalHour"] = price;
            assert!(listed(&one, Capacity::OnDemand, now()).is_none());
        }
        let mut one = offer();
        one["duration"] = Value::Null;
        assert!(listed(&one, Capacity::OnDemand, now()).is_none());
        let mut one = offer();
        one["cpu_ram"] = Value::Null;
        let one = listed(&one, Capacity::OnDemand, now()).expect("listed");
        assert_eq!(one.offer.specs.memory_mib, None);
    }

    #[test]
    fn nothing_dearer_than_agreed_is_taken() {
        let one = listed(&offer(), Capacity::OnDemand, now()).expect("listed");
        assert_eq!(not_dearer(&one, Usd::from_micros(350_100)), Ok(()));
        let failure = not_dearer(&one, Usd::from_micros(350_099)).expect_err("dearer");
        assert_eq!(failure.kind, FailureKind::NoCapacity);
        assert!(failure.message.contains("$0.3501") && failure.message.contains("$0.350099"));
    }
}
