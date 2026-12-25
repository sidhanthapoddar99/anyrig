//! What a server costs in an hour: its cores, its memory, its GPUs, its disk and its public address, by Google's
//! own price list.
//!
//! A type without a sure price for every part is no offer, and never one for nothing. The lists are large and
//! change seldom, so what counts in a region is kept for a day. All of it is public.

pub(crate) mod families;
pub(crate) mod skus;
pub(crate) mod types;

use std::{collections::BTreeMap, path::PathBuf};

use anyrig_base::files;
use anyrig_provider_contract::{Failure, FailureKind, More, Offer};
use anyrig_types::{money::Usd, server::Capacity};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{
    GoogleCloud,
    call::{refused::Refused, words::is_name},
    price::{
        families::{FAMILIES, Family, GPUS, known},
        skus::{COMPUTE_ENGINE, GIB_HOUR, GIB_MONTH, HOUR, Pair, Sku, pair, single},
        types::{Type, checked},
    },
};

/// The disk of every server, in GiB, unless its image needs a larger one.
pub(crate) const DISK: u64 = 30;
/// The price of a disk is for a month. The hours of the shortest month make an hour cost the most.
const HOURS: u128 = 28 * 24;
/// The parts of a dollar in a micro dollar.
const MICRO: u128 = 1_000_000;
pub(crate) const KEPT: SignedDuration = SignedDuration::from_hours(24);
/// Raised with each change of the file, so that an older one is asked for again.
const VERSION: u32 = 1;

/// The prices of one region, as they are kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Prices {
    version: u32,
    region: String,
    pub(crate) at: Timestamp,
    /// By the family: a core for an hour, and a GiB for an hour.
    cores: BTreeMap<String, Pair>,
    memory: BTreeMap<String, Pair>,
    /// By Google's name of the GPU.
    gpus: BTreeMap<String, Pair>,
    pub(crate) address: Pair,
    /// A GiB for a month.
    pub(crate) disk: Option<u64>,
    pub(crate) snapshot: Option<u64>,
    pub(crate) image: Option<u64>,
    /// How large the image with the driver is. Without it no type with a GPU is offered.
    pub(crate) gpu_disk: Option<u64>,
    pub(crate) types: BTreeMap<String, Type>,
}

impl Prices {
    fn read(region: &str, at: Timestamp, skus: &[Sku]) -> Self {
        let families = |words: fn(&Family) -> &'static str, unit: &str| {
            let one = |family: &Family| (family.name.to_owned(), pair(skus, words(family), unit));
            FAMILIES.iter().map(one).collect()
        };
        let stays = |words: &str| single(skus, Capacity::OnDemand, &[words], GIB_MONTH);
        Self {
            version: VERSION,
            region: region.to_owned(),
            at,
            cores: families(|family| family.core, HOUR),
            memory: families(|family| family.memory, GIB_HOUR),
            gpus: GPUS
                .iter()
                .map(|gpu| (gpu.name.to_owned(), pair(skus, gpu.words, HOUR)))
                .collect(),
            address: Pair {
                demand: single(
                    skus,
                    Capacity::OnDemand,
                    &["External IP Charge on a Standard VM"],
                    HOUR,
                ),
                spot: single(
                    skus,
                    Capacity::Spot,
                    &["External IP Charge on a Spot Preemptible VM"],
                    HOUR,
                ),
            },
            disk: stays("Balanced PD Capacity"),
            snapshot: stays("Storage PD Snapshot"),
            image: stays("Storage Image"),
            gpu_disk: None,
            types: BTreeMap::new(),
        }
    }

    /// The disk that a server of this type gets when nobody asks for a larger one.
    pub(crate) fn usual_disk(&self, kind: &Type) -> Option<u64> {
        match kind.gpu {
            None => Some(DISK),
            Some(_) => self.gpu_disk.map(|size| size.max(DISK)),
        }
    }

    /// Everything that one hour costs, rounded up. `None` when one part has no sure price.
    pub(crate) fn hour(&self, kind: &Type, capacity: Capacity, disk_gib: u64) -> Option<Usd> {
        let family = kind.family();
        let core = u128::from(self.cores.get(family)?.of(capacity)?);
        let memory = u128::from(self.memory.get(family)?.of(capacity)?);
        let mut sum = (core * u128::from(kind.quarters())).div_ceil(4)
            + (memory * u128::from(kind.memory_mib)).div_ceil(1024);
        if let Some(gpu) = &kind.gpu {
            let each = self.gpus.get(&gpu.name)?.of(capacity)?;
            sum += u128::from(each) * u128::from(gpu.count);
        }
        sum += (u128::from(self.disk?) * u128::from(disk_gib)).div_ceil(HOURS);
        // An address of a Spot server costs less. Without a line for that the usual price is enough.
        let address = self.address.of(capacity).or(self.address.demand)?;
        sum += u128::from(address);
        u64::try_from(sum.div_ceil(MICRO))
            .ok()
            .map(Usd::from_micros)
    }

    /// Everything that can be started, with what it costs at most.
    ///
    /// The price of Spot moves while a server runs, and what is set aside for one has to be enough. So it is
    /// offered at the price on demand, with the price of now beside it.
    ///
    /// Each one has at least a disk of `least_gib`, and the usual one of its type where that is larger.
    pub(crate) fn offers(&self, least_gib: u64) -> Vec<Offer> {
        let mut offers = Vec::new();
        for (name, kind) in &self.types {
            let Some(disk) = self.usual_disk(kind) else {
                continue;
            };
            let disk = disk.max(least_gib);
            let Some(most) = self.hour(kind, Capacity::OnDemand, disk) else {
                continue;
            };
            let offer = |capacity, more| Offer {
                server_type: name.clone(),
                region: self.region.clone(),
                capacity,
                price_per_hour: most,
                specs: kind.specs(),
                as_of: self.at,
                more,
            };
            offers.push(offer(Capacity::OnDemand, More::default()));
            // A Spot price above the usual one would not hold what is promised here.
            let spot = self.hour(kind, Capacity::Spot, disk);
            if let Some(now) = spot.filter(|now| *now <= most) {
                let more = More {
                    now_per_hour: Some(now),
                    ..More::default()
                };
                offers.push(offer(Capacity::Spot, more));
            }
        }
        offers
    }

    /// The type of this name, with its price for a disk of this size. It refuses a type without a sure price,
    /// and never starts one at a guess.
    pub(crate) fn kind(&self, name: &str) -> Result<&Type, Failure> {
        checked(name)?;
        self.types.get(name).ok_or_else(|| {
            let why = format!("No zone of {} has the type {name}", self.region);
            Failure::new(FailureKind::WrongRegion, why)
        })
    }

    pub(crate) fn no_price(&self, name: &str) -> Failure {
        let why = format!(
            "Google's price list has no single price for every part of {name} in {}, so anyrig does not start it",
            self.region
        );
        Failure::new(FailureKind::Unsupported, why).with_fix("Choose another type: anyrig types")
    }

    /// Nothing can be offered without these two, so a list without them is a mistake and no empty shop.
    fn is_whole(&self) -> Result<(), Failure> {
        let has_a_type = self
            .cores
            .iter()
            .any(|(family, price)| price.demand.is_some() && known(family).is_some());
        let what = match (self.disk, self.address.demand) {
            (None, _) => "a balanced disk",
            (_, None) => "a public address",
            _ if !has_a_type => "a core of any family",
            _ => return Ok(()),
        };
        let why = format!(
            "Google's price list has no single line for {what} in {}, so no price there is sure",
            self.region
        );
        Err(Failure::new(FailureKind::Unsupported, why)
            .with_fix("Update anyrig, and report it if it stays: anyrig update"))
    }
}

impl GoogleCloud {
    /// The prices of a region: from the file while they are fresh, and from Google otherwise.
    pub(crate) async fn prices(&self, region: &str) -> Result<Prices, Refused> {
        self.prices_within(region, KEPT).await
    }

    /// The same, where the file only counts while it is younger than this.
    pub(crate) async fn prices_within(
        &self,
        region: &str,
        moment: SignedDuration,
    ) -> Result<Prices, Refused> {
        // The region becomes a part of the file's name, and this refuses everything else.
        let place = self.caller.place(region);
        if !is_name(region) {
            return Err(place.await.err().unwrap_or_else(|| {
                Failure::new(FailureKind::WrongRegion, "This is no region").into()
            }));
        }
        let file = self.price_file(region);
        let now = self.caller.clock.now();
        if let Ok(Some(text)) = files::read_private(&file)
            && let Ok(kept) = serde_json::from_slice::<Prices>(&text)
            && kept.version == VERSION
            && kept.region == region
            && kept.at <= now
            && now < kept.at + moment
        {
            return Ok(kept);
        }
        let place = place.await?;
        let zones = place.zones();
        let (skus, gpu_disk) =
            tokio::try_join!(self.caller.skus(COMPUTE_ENGINE, region), self.gpu_disk())?;
        let mut prices = Prices::read(region, now, &skus);
        prices.is_whole()?;
        prices.gpu_disk = gpu_disk;
        prices.types = self.caller.types(&zones, gpu_disk.is_some()).await?;
        // Without a file the next command asks again, and nothing else is lost.
        if !prices.types.is_empty()
            && files::private_folder(&self.prices).is_ok()
            && let Ok(text) = serde_json::to_vec(&prices)
        {
            let _ = files::write_private(&file, &text);
        }
        Ok(prices)
    }

    fn price_file(&self, region: &str) -> PathBuf {
        self.prices.join(format!("google-cloud-{region}.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prices() -> Prices {
        let pair = |demand| Pair {
            demand: Some(demand),
            spot: None,
        };
        let mut prices = Prices::read("us-central1", Timestamp::UNIX_EPOCH, &[]);
        prices.cores = [("e2".to_owned(), pair(21_811_590_000))].into();
        prices.memory = [("e2".to_owned(), pair(2_923_530_000))].into();
        prices
    }

    fn kind(name: &str, cpus: u32, memory_mib: u64) -> Type {
        Type {
            name: name.to_owned(),
            cpus,
            memory_mib,
            gpu: None,
            zones: Vec::new(),
        }
    }

    #[test]
    fn a_price_is_the_sum_of_its_parts_and_is_missing_with_any_of_them() {
        let mut prices = prices();
        let medium = kind("e2-medium", 2, 4096);
        assert_eq!(prices.hour(&medium, Capacity::OnDemand, 0), None);
        // The smallest amounts there are, so that only cores and memory are left in the sum.
        prices.disk = Some(1);
        prices.address.demand = Some(1);
        let hour = |kind: &Type| prices.hour(kind, Capacity::OnDemand, 0);
        // $0.03350571 and $0.06701142, and what is less than a millionth is rounded up.
        assert_eq!(hour(&medium), Some(Usd::from_micros(33_506)));
        let two = kind("e2-standard-2", 2, 8192);
        assert_eq!(hour(&two), Some(Usd::from_micros(67_012)));
        assert_eq!(prices.hour(&two, Capacity::Spot, 0), None);
        assert_eq!(hour(&kind("n2-standard-2", 2, 8192)), None);
    }

    /// What is shown for a larger disk is what its start is held to, and a smaller one gets the usual disk.
    #[test]
    fn an_offer_with_a_larger_disk_costs_what_its_start_does() {
        let mut prices = prices();
        prices.disk = Some(100_000_000_000);
        prices.address.demand = Some(1);
        let two = kind("e2-standard-2", 2, 8192);
        prices.types.insert("e2-standard-2".to_owned(), two.clone());
        let shown = |gib| {
            let offers = prices.offers(gib);
            offers.first().map(|offer| offer.price_per_hour)
        };
        assert_eq!(shown(500), prices.hour(&two, Capacity::OnDemand, 500));
        assert!(shown(500) > shown(DISK));
        assert_eq!(shown(0), shown(DISK));
    }
}
