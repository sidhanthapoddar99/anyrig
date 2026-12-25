//! What a server costs in an hour: the machine, its disk and its public address, by Azure's own price list.
//!
//! A size without exactly one price is no offer, and never one for nothing. The list is large and changes
//! seldom, so it is kept for a day.

use std::collections::BTreeMap;

use anyrig_base::files;
use anyrig_provider_contract::{More, Offer};
use anyrig_types::{money::Usd, server::Capacity};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::pick::{address, disks, machines};
use crate::{call::Caller, group::region, list::usd, refused::Refused, size::Size};

/// The disk of a server when nobody asks for more, in GiB. Ubuntu's image needs about 30.
pub(crate) const DISK: u32 = 32;
/// The sizes in which Azure sells this kind of disk. A disk in between pays for the next larger one.
pub(super) const DISKS: [(u32, &str); 8] = [
    (32, "E4"),
    (64, "E6"),
    (128, "E10"),
    (256, "E15"),
    (512, "E20"),
    (1024, "E30"),
    (2048, "E40"),
    (4096, "E50"),
];
/// The price of a disk is for a month. The hours of the shortest month make an hour cost the most.
const HOURS: u128 = 28 * 24;
const KEPT: SignedDuration = SignedDuration::from_hours(24);
/// Raised with each change of the file, so that an older one is asked for again.
const VERSION: u32 = 1;

/// The prices of one region for one subscription, as they are kept. Beside the ID of the subscription, which
/// opens nothing, all of it is public.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Prices {
    version: u32,
    subscription: String,
    region: String,
    at: Timestamp,
    /// For an hour, in a trillionth of a dollar.
    address: Option<u64>,
    /// For a month, by its GiB.
    disks: BTreeMap<u32, u64>,
    sizes: Vec<Price>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Price {
    size: Size,
    /// The machine alone, for an hour.
    hour: u64,
    /// The same as Spot, where Azure sells it so.
    spot: Option<u64>,
}

impl Prices {
    /// What a disk of so many GiB and an address cost in an hour. They bill on after the machine was freed.
    fn rest(&self, disk_gib: u32) -> Option<u128> {
        let (_, disk) = self.disks.range(disk_gib..).next()?;
        let disk = u128::from(*disk).div_ceil(HOURS);
        Some(disk + u128::from(self.address?))
    }

    /// The most that an hour of this server can cost. The price of Spot moves while a server runs, and Azure
    /// never takes more for it than the price on demand.
    pub(crate) fn most(&self, name: &str, disk_gib: u32) -> Option<Usd> {
        let price = self.sizes.iter().find(|price| price.size.name == name)?;
        usd(u128::from(price.hour) + self.rest(disk_gib)?)
    }

    /// The sizes that can be started with this capacity, with the price of the machine alone.
    pub(crate) fn priced(&self, capacity: Capacity) -> impl Iterator<Item = (&Size, u64)> {
        let sizes = self.sizes.iter().filter(move |price| {
            price.size.barred.is_none() && (capacity == Capacity::OnDemand || price.is_spot())
        });
        sizes.map(|price| (&price.size, price.hour))
    }

    /// With a disk of this size. Where Azure's list has none that large, nothing is offered.
    pub(crate) fn offers(&self, disk_gib: u32) -> Vec<Offer> {
        let Some(rest) = self.rest(disk_gib) else {
            return Vec::new();
        };
        let mut offers = Vec::new();
        for price in self.sizes.iter().filter(|its| its.size.barred.is_none()) {
            let Some(most) = usd(u128::from(price.hour) + rest) else {
                continue;
            };
            let offer = |capacity, now_per_hour| Offer {
                server_type: price.size.name.clone(),
                region: self.region.clone(),
                capacity,
                price_per_hour: most,
                specs: price.size.specs.clone(),
                as_of: self.at,
                more: More {
                    now_per_hour,
                    after_end_per_hour: usd(rest),
                    ..More::default()
                },
            };
            offers.push(offer(Capacity::OnDemand, None));
            if let Some(spot) = price.spot.filter(|_| price.size.spot) {
                offers.push(offer(Capacity::Spot, usd(u128::from(spot) + rest)));
            }
        }
        offers
    }

    pub(crate) fn disk_gib_month(&self) -> Option<Usd> {
        let month = self.disks.get(&DISK)?;
        usd(u128::from(*month).div_ceil(DISK.into()))
    }

    pub(crate) fn address_hour(&self) -> Option<Usd> {
        usd(self.address?.into())
    }
}

impl Price {
    fn is_spot(&self) -> bool {
        self.size.spot && self.spot.is_some()
    }
}

impl Caller {
    /// The prices of a region: from the file while they are fresh, and from Azure otherwise.
    pub(crate) async fn prices(&self, place: &str) -> Result<Prices, Refused> {
        let place = region(place)?;
        match self.kept_prices(place) {
            Some(kept) => Ok(kept),
            None => self.prices_anew(place, SignedDuration::ZERO).await,
        }
    }

    /// The same from Azure itself. Only a file that is younger than this counts.
    pub(crate) async fn prices_anew(
        &self,
        place: &str,
        moment: SignedDuration,
    ) -> Result<Prices, Refused> {
        let place = region(place)?;
        let now = self.clock.now();
        if let Some(kept) = self.kept_prices(place)
            && now.duration_since(kept.at) < moment
        {
            return Ok(kept);
        }
        let prices = self.ask_for_prices(place, now).await?;
        // Without a file the next command asks again, and nothing else is lost. A region without a single
        // offer is not kept, because that may be a mistake of the moment.
        if !prices.offers(DISK).is_empty()
            && files::private_folder(&self.prices).is_ok()
            && let Ok(text) = serde_json::to_vec(&prices)
        {
            let _ = files::write_private(&self.price_file(place), &text);
        }
        Ok(prices)
    }

    /// Those of the file, while they are fresh. It asks nobody.
    pub(crate) fn kept_prices(&self, place: &str) -> Option<Prices> {
        let text = files::read_private(&self.price_file(place)).ok()??;
        let kept: Prices = serde_json::from_slice(&text).ok()?;
        let now = self.clock.now();
        let is_fresh = kept.version == VERSION
            && kept.region == place
            && kept.subscription == self.login.subscription
            && kept.at <= now
            && now.duration_since(kept.at) < KEPT;
        is_fresh.then_some(kept)
    }

    fn price_file(&self, place: &str) -> std::path::PathBuf {
        let name = format!("azure-{}-{place}.json", self.login.subscription);
        self.prices.join(name)
    }

    async fn ask_for_prices(&self, place: &str, now: Timestamp) -> Result<Prices, Refused> {
        let here = format!("armRegionName eq '{place}' and priceType eq 'Consumption'");
        let machine_lines = format!("serviceName eq 'Virtual Machines' and {here}");
        let disk_lines = format!("productName eq 'Standard SSD Managed Disks' and {here}");
        let address_lines =
            format!("productName eq 'IP Addresses' and skuName eq 'Standard' and {here}");
        let (machine_lines, disk_lines, address_lines, sizes) = tokio::try_join!(
            self.lines(&machine_lines),
            self.lines(&disk_lines),
            self.lines(&address_lines),
            self.sizes(place),
        )?;
        let hours = machines(&machine_lines, now);
        let sizes = sizes.into_iter().filter_map(|size| {
            let of = |spot| hours.get(&(size.name.clone(), spot)).copied();
            Some(Price {
                hour: of(false)?,
                spot: of(true),
                size,
            })
        });
        Ok(Prices {
            version: VERSION,
            subscription: self.login.subscription.clone(),
            region: place.to_owned(),
            at: now,
            address: address(&address_lines, now),
            disks: disks(&disk_lines, now),
            sizes: sizes.collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::list::Line;

    const D2: &str = "Standard_D2s_v5";

    fn line(product: &str, sku: &str, meter: &str, unit: &str, price: f64) -> Line {
        serde_json::from_value(json!({
            "type": "Consumption", "currencyCode": "USD", "tierMinimumUnits": 0.0,
            "effectiveStartDate": "2020-01-01T00:00:00Z", "armSkuName": D2,
            "productName": product, "skuName": sku, "meterName": meter,
            "unitOfMeasure": unit, "retailPrice": price,
        }))
        .expect("a line")
    }

    fn now() -> Timestamp {
        "2026-01-01T00:00:00Z".parse().expect("a time")
    }

    #[test]
    fn only_the_price_of_linux_counts() {
        let hour = |product: &str, sku: &str, price| line(product, sku, "D2s v5", "1 Hour", price);
        let mut reserved = hour("Dsv5 Series", "D2s v5", 519.0);
        reserved.kind = Some("Reservation".to_owned());
        let mut over = hour("Dsv5 Series", "D2s v5", 0.05);
        over.effective_end_date = Some("2025-01-01T00:00:00Z".parse().expect("a time"));
        let mut lines = vec![
            hour("Dsv5 Series", "D2s v5", 0.096),
            hour("Dsv5 Series", "D2s v5 Spot", 0.020266),
            hour("Dsv5 Series", "D2s v5 Low Priority", 0.0192),
            hour("Dsv5 Series Windows", "D2s v5", 0.188),
            hour("Dsv5 Series Windows VM", "D2s v5", 0.188),
            hour("Dsv5 Series Cloud Services", "D2s v5", 0.1),
            reserved,
            over,
        ];
        let found = machines(&lines, now());
        assert_eq!(found.get(&(D2.to_owned(), false)), Some(&96_000_000_000));
        assert_eq!(found.get(&(D2.to_owned(), true)), Some(&20_266_000_000));
        // A second price makes both uncertain, and then there is none.
        lines.push(hour("Dsv5 Series", "D2s v5", 0.097));
        assert_eq!(machines(&lines, now()).get(&(D2.to_owned(), false)), None);
    }

    #[test]
    fn a_server_costs_its_machine_its_disk_and_its_address() {
        let disk = line(
            "Standard SSD Managed Disks",
            "E4 LRS",
            "E4 LRS Disk",
            "1/Month",
            2.4,
        );
        let address_line = line(
            "IP Addresses",
            "Standard",
            "Standard IPv4 Static Public IP",
            "1 Hour",
            0.005,
        );
        let mut prices = Prices {
            version: VERSION,
            subscription: String::new(),
            region: "eastus".to_owned(),
            at: now(),
            address: address(&[address_line], now()),
            disks: disks(&[disk], now()),
            sizes: vec![Price {
                size: Size {
                    name: D2.to_owned(),
                    family: None,
                    specs: anyrig_types::specs::Specs::default(),
                    generations: None,
                    spot: false,
                    barred: None,
                },
                hour: 96_000_000_000,
                spot: Some(1),
            }],
        };
        // $0.096 for the machine, $2.40 over the 672 hours of February for the disk, $0.005 for the address.
        assert_eq!(prices.most(D2, DISK), Some(Usd::from_micros(104_572)));
        let offers = prices.offers(DISK);
        assert_eq!(
            offers.len(),
            1,
            "a size without Spot is not offered as Spot"
        );
        assert_eq!(
            offers[0].more.after_end_per_hour,
            Some(Usd::from_micros(8_572))
        );
        // A larger disk has no price here, so such a server has none either.
        assert_eq!(prices.most(D2, 64), None);
        assert_eq!(prices.offers(64), []);
        // With one it is offered at the price that its start is held to, and the next larger one is what Azure sells.
        prices.disks.insert(128, 9_600_000_000_000);
        for gib in [64, 100, 128] {
            let shown = prices.offers(gib).pop().map(|offer| offer.price_per_hour);
            assert_eq!(shown, Some(Usd::from_micros(115_286)), "{gib}");
            assert_eq!(shown, prices.most(D2, gib));
        }
    }
}
