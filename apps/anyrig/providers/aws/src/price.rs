//! What a server costs in an hour: the server itself, its disk and its public address, by AWS's own price list.
//!
//! A price counts only when the list has exactly one for it. A type without one is no offer, and never one for
//! nothing. The list is large and changes seldom, so it is kept for a day.

mod beside;
mod list;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use anyrig_base::files;
use anyrig_provider_contract::Offer;
use anyrig_types::{money::Usd, server::Capacity, specs::Specs};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{
    call::{Caller, known, param},
    refused::Refused,
    xml,
};
use list::{DOLLAR, Product, single};

pub(crate) use beside::is_usage;
pub(crate) use list::{amount, usd};

/// The disk of every server, in GB.
pub(crate) const DISK: u64 = 30;
/// The price of a disk is for a month. The hours of the shortest month make an hour cost the most.
const HOURS: u128 = 28 * 24;
const KEPT: SignedDuration = SignedDuration::from_hours(24);
/// Raised with each change of the file, so that an older one is asked for again.
const VERSION: u32 = 3;
/// The system in the list of spot prices.
const LINUX: &str = "Linux/UNIX";

/// The prices of one region, as they are kept. All of it is public.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Prices {
    version: u32,
    region: String,
    at: Timestamp,
    /// A GB of the disk for a month, in a trillionth of a dollar.
    disk: u64,
    /// The address for an hour.
    address: u64,
    types: BTreeMap<String, Price>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Price {
    /// The server alone.
    hour: u64,
    /// AWS sells it as Spot in this region.
    spot: bool,
    specs: Specs,
}

impl Prices {
    /// Everything that can be started, with what it costs at most.
    ///
    /// The price of Spot rises and falls while a server runs. What is set aside for one has to be enough, so
    /// it is offered at the price on demand, and its start tells AWS never to take more than that.
    pub(crate) fn offers(&self) -> Vec<Offer> {
        let mut offers = Vec::new();
        for (name, price) in &self.types {
            let Some(price_per_hour) = self.with(price.hour, DISK) else {
                continue;
            };
            let offer = |capacity| Offer {
                server_type: name.clone(),
                region: self.region.clone(),
                capacity,
                price_per_hour,
                specs: price.specs.clone(),
                as_of: self.at,
                more: anyrig_provider_contract::More::default(),
            };
            offers.push(offer(Capacity::OnDemand));
            if price.spot {
                offers.push(offer(Capacity::Spot));
            }
        }
        offers
    }

    /// A disk of this size and the address, for an hour, rounded up.
    fn rest(&self, gib: u64) -> u128 {
        let disk = (u128::from(self.disk) * u128::from(gib)).div_ceil(HOURS);
        disk + u128::from(self.address)
    }

    /// The whole hour of a server that costs this alone.
    fn with(&self, server: u64, gib: u64) -> Option<Usd> {
        let micros = (u128::from(server) + self.rest(gib)).div_ceil(1_000_000);
        u64::try_from(micros).ok().map(Usd::from_micros)
    }

    /// The whole hour of this type on demand, with a disk of this size and its address.
    pub(crate) fn whole(&self, server_type: &str, gib: u64) -> Option<Usd> {
        self.with(self.types.get(server_type)?.hour, gib)
    }

    /// The price on demand of the server alone, as AWS takes an amount.
    pub(crate) fn most(&self, server_type: &str) -> Option<String> {
        Some(as_text(self.types.get(server_type)?.hour))
    }

    /// The most for the server alone when the whole hour may cost no more than this bid, and never more than on
    /// demand. `None` when nothing is left for the server.
    pub(crate) fn bid(&self, server_type: &str, gib: u64, bid: Usd) -> Option<String> {
        let whole = u128::from(bid.micros()) * 1_000_000;
        let left = u64::try_from(whole.checked_sub(self.rest(gib))?).ok()?;
        let most = left.min(self.types.get(server_type)?.hour);
        (most > 0).then(|| as_text(most))
    }
}

fn as_text(price: u64) -> String {
    let (whole, part) = (price / DOLLAR, price % DOLLAR);
    format!("{whole}.{part:012}")
}

impl Caller {
    /// The prices of a region: from the file while they are fresh, and from AWS otherwise.
    pub(crate) async fn prices(&self, folder: &Path, region: &str) -> Result<Prices, Refused> {
        let region = known(region)?;
        let file = place(folder, region);
        let now = self.clock.now();
        if let Some(kept) = read(&file).filter(|kept| kept.region == region)
            && kept.version == VERSION
            && kept.at <= now
            && now < kept.at + KEPT
        {
            return Ok(kept);
        }
        let prices = self.ask_for_prices(region, now).await?;
        // Without a file the next command asks again, and nothing else is lost. A region without a single
        // offer is not kept, because that may be a mistake of the moment.
        if !prices.types.is_empty()
            && files::private_folder(folder).is_ok()
            && let Ok(text) = serde_json::to_vec(&prices)
        {
            let _ = files::write_private(&file, &text);
        }
        Ok(prices)
    }

    async fn ask_for_prices(&self, region: &str, now: Timestamp) -> Result<Prices, Refused> {
        let servers = [
            ("regionCode", region),
            ("operatingSystem", "Linux"),
            ("tenancy", "Shared"),
            ("preInstalledSw", "NA"),
            ("capacitystatus", "Used"),
            ("operation", "RunInstances"),
        ];
        let disks = [("regionCode", region), ("volumeApiName", "gp3")];
        let addresses = [("regionCode", region), ("group", "VPCPublicIPv4Address")];
        let (servers, disks, addresses) = tokio::try_join!(
            self.products("AmazonEC2", &servers),
            self.products("AmazonEC2", &disks),
            self.products("AmazonVPC", &addresses),
        )?;
        let mut prices = Prices {
            version: VERSION,
            region: region.to_owned(),
            at: now,
            disk: 0,
            address: 0,
            types: BTreeMap::new(),
        };
        let disk = single(
            disks
                .iter()
                .filter(|p| p.usage.ends_with("EBS:VolumeUsage.gp3")),
            "GB-Mo",
        );
        let address = single(
            addresses
                .iter()
                .filter(|p| p.usage.ends_with("PublicIPv4:InUseAddress")),
            "Hrs",
        );
        let (Some(disk), Some(address)) = (disk, address) else {
            return Ok(prices);
        };
        (prices.disk, prices.address) = (disk, address);
        let mut by_type: BTreeMap<&str, Vec<&Product>> = BTreeMap::new();
        for product in servers.iter().filter(|p| p.usage.contains("BoxUsage:")) {
            if let Some(name) = &product.server_type {
                by_type.entry(name).or_default().push(product);
            }
        }
        if by_type.is_empty() {
            return Ok(prices);
        }
        let (spot, mut types) =
            tokio::try_join!(self.sold_as_spot(region, now), self.types(region))?;
        for (name, products) in by_type {
            if let Some(hour) = single(products.into_iter(), "Hrs") {
                let price = Price {
                    hour,
                    spot: spot.contains(name),
                    specs: types.remove(name).unwrap_or_default(),
                };
                prices.types.insert(name.to_owned(), price);
            }
        }
        Ok(prices)
    }

    /// The types that have a price as Spot right now.
    async fn sold_as_spot(
        &self,
        region: &str,
        now: Timestamp,
    ) -> Result<BTreeSet<String>, Refused> {
        let now = now.strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
        let params = vec![
            param("StartTime", &now),
            param("EndTime", &now),
            param("ProductDescription.1", LINUX),
        ];
        let read = |root: roxmltree::Node<'_, '_>| {
            let mut names = Vec::new();
            for item in xml::items(root, "spotPriceHistorySet")? {
                let price = xml::needed(item, "spotPrice")?;
                if amount(price).is_some() && xml::needed(item, "productDescription")? == LINUX {
                    names.push(xml::needed(item, "instanceType")?.to_owned());
                }
            }
            Ok(names)
        };
        let all = self
            .all(region, "DescribeSpotPriceHistory", params, read)
            .await?;
        Ok(all.into_iter().collect())
    }
}

fn place(folder: &Path, region: &str) -> PathBuf {
    folder.join(format!("aws-{region}.json"))
}

fn read(file: &Path) -> Option<Prices> {
    serde_json::from_slice(&files::read_private(file).ok()??).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_never_rounded_down() {
        let price = Price {
            hour: 10_400_000_000,
            spot: true,
            specs: Specs::default(),
        };
        let prices = Prices {
            version: VERSION,
            region: "eu-central-1".to_owned(),
            at: Timestamp::UNIX_EPOCH,
            disk: 0,
            address: 5_000_000_001,
            types: BTreeMap::from([("t3.micro".to_owned(), price)]),
        };
        let offers = prices.offers();
        assert_eq!(offers.len(), 2);
        for offer in offers {
            assert_eq!(offer.price_per_hour, Usd::from_micros(15_401));
        }
        assert_eq!(prices.most("t3.micro").as_deref(), Some("0.010400000000"));
        assert_eq!(prices.most("t3.nano"), None);
        // A bid is for the whole hour, and never lifts the price over the one on demand.
        let bid = |micros| prices.bid("t3.micro", DISK, Usd::from_micros(micros));
        assert_eq!(bid(6_000).as_deref(), Some("0.000999999999"));
        assert_eq!(bid(900_000).as_deref(), Some("0.010400000000"));
        assert_eq!((bid(5_000), bid(0)), (None, None));
    }
}
