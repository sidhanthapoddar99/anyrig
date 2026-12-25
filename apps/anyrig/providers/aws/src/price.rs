//! What a server costs in an hour: the server itself, its disk and its public address, by AWS's own price list.
//!
//! A price counts only when the list has exactly one for it. A type without one is no offer, and never one for
//! nothing. The list is large and changes seldom, so it is kept for a day.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use anyrig_base::files;
use anyrig_provider_contract::Offer;
use anyrig_types::{money::Usd, server::Capacity, specs::Specs};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    call::{Caller, known, param},
    refused::{Refused, unreadable},
    xml,
};

/// The disk of every server, in GB.
pub(crate) const DISK: u64 = 30;
/// The price of a disk is for a month. The hours of the shortest month make an hour cost the most.
const HOURS: u128 = 28 * 24;
const KEPT: SignedDuration = SignedDuration::from_hours(24);
/// Raised with each change of the file, so that an older one is asked for again.
const VERSION: u32 = 2;
/// The one list of prices for all regions, and where it is asked.
const PLACE: (&str, &str) = ("us-east-1", "pricing");
const PRODUCTS: &str = "AWSPriceListService.GetProducts";
const PAGES: usize = 200;
/// The system in the list of spot prices.
const LINUX: &str = "Linux/UNIX";

/// The prices of one region, as they are kept. All of it is public.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Prices {
    version: u32,
    region: String,
    at: Timestamp,
    /// The disk and the address, for an hour, in a trillionth of a dollar.
    rest: u64,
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
            let micros = (u128::from(price.hour) + u128::from(self.rest)).div_ceil(1_000_000);
            let Ok(micros) = u64::try_from(micros) else {
                continue;
            };
            let offer = |capacity| Offer {
                server_type: name.clone(),
                region: self.region.clone(),
                capacity,
                price_per_hour: Usd::from_micros(micros),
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

    /// The price on demand of the server alone, as AWS takes an amount.
    pub(crate) fn most(&self, server_type: &str) -> Option<String> {
        let price = self.types.get(server_type)?.hour;
        let (whole, part) = (price / DOLLAR, price % DOLLAR);
        Some(format!("{whole}.{part:012}"))
    }
}

/// The parts of a dollar in which prices are added up. The list has ten decimals.
const DOLLAR: u64 = 1_000_000_000_000;

fn amount(text: &str) -> Option<u64> {
    let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !is_number(whole) || !is_number(part) || part.len() > 12 {
        return None;
    }
    let part: u64 = format!("{part:0<12}").parse().ok()?;
    let whole: u64 = whole.parse().ok()?;
    let all = whole.checked_mul(DOLLAR)?.checked_add(part)?;
    (all > 0).then_some(all)
}

impl Caller {
    /// The prices of a region: from the file while they are fresh, and from AWS otherwise. With `is_anew` the file
    /// does not count.
    pub(crate) async fn prices(
        &self,
        folder: &Path,
        region: &str,
        is_anew: bool,
    ) -> Result<Prices, Refused> {
        let region = known(region)?;
        let file = place(folder, region);
        let now = self.clock.now();
        if !is_anew
            && let Some(kept) = read(&file).filter(|kept| kept.region == region)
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
            rest: 0,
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
        let disk = (u128::from(disk) * u128::from(DISK)).div_ceil(HOURS);
        prices.rest = u64::try_from(disk + u128::from(address)).unwrap_or(u64::MAX);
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

    /// Whether this login may ask for prices, with the smallest question that shows it. A start asks for them
    /// first, so a login without that right starts nothing.
    pub(crate) async fn may_ask_for_prices(&self, region: &str) -> Result<(), Refused> {
        let filters = [("regionCode", region), ("volumeApiName", "gp3")];
        let mut asked = question("AmazonEC2", &filters);
        asked["MaxResults"] = json!(1);
        self.json(PLACE, PRODUCTS, &asked).await.map(drop)
    }

    /// Every product in the price list that these filters leave.
    async fn products(
        &self,
        service: &str,
        filters: &[(&str, &str)],
    ) -> Result<Vec<Product>, Refused> {
        let mut asked = question(service, filters);
        let action = "pricing:GetProducts";
        let mut products = Vec::new();
        for _ in 0..PAGES {
            let answer = self.json(PLACE, PRODUCTS, &asked).await?;
            let list = answer.get("PriceList").and_then(Value::as_array);
            for text in list.ok_or_else(|| unreadable(action, "it has no PriceList"))? {
                let product = text
                    .as_str()
                    .and_then(|text| serde_json::from_str(text).ok());
                let product = product.as_ref().and_then(Product::read);
                products
                    .push(product.ok_or_else(|| unreadable(action, "a product in it is broken"))?);
            }
            let next = answer
                .get("NextToken")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if next.is_empty() {
                return Ok(products);
            }
            if asked.get("NextToken").and_then(Value::as_str) == Some(next) {
                break;
            }
            asked["NextToken"] = json!(next);
        }
        Err(unreadable(action, "it never ends"))
    }
}

/// What the price list is asked: the products of a service that all of these filters fit.
fn question(service: &str, filters: &[(&str, &str)]) -> Value {
    let filter = |(field, value): &(&str, &str)| json!({ "Type": "TERM_MATCH", "Field": field, "Value": value });
    json!({
        "ServiceCode": service,
        "FormatVersion": "aws_v1",
        "MaxResults": 100,
        "Filters": filters.iter().map(filter).collect::<Vec<_>>(),
    })
}

/// One entry of the price list.
struct Product {
    usage: String,
    server_type: Option<String>,
    /// The unit and the amount of every price on demand that it has.
    prices: Vec<(String, String)>,
}

impl Product {
    fn read(product: &Value) -> Option<Self> {
        let attributes = product.get("product")?.get("attributes")?;
        let word = |name: &str| {
            attributes
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let mut prices = Vec::new();
        // One that is only sold for a year at a time has none.
        let terms = product
            .get("terms")?
            .get("OnDemand")
            .and_then(Value::as_object);
        for term in terms.into_iter().flat_map(|terms| terms.values()) {
            for price in term.get("priceDimensions")?.as_object()?.values() {
                let unit = price.get("unit")?.as_str()?.to_owned();
                let usd = price.get("pricePerUnit")?.get("USD");
                let usd = usd.and_then(Value::as_str).unwrap_or_default();
                prices.push((unit, usd.to_owned()));
            }
        }
        Some(Self {
            usage: word("usagetype")?,
            server_type: word("instanceType"),
            prices,
        })
    }
}

/// The one price of all these products. None when there is another number of them, or it is nothing.
fn single<'a>(products: impl Iterator<Item = &'a Product>, unit: &str) -> Option<u64> {
    let prices: Vec<_> = products.flat_map(|product| &product.prices).collect();
    match prices.as_slice() {
        [(its_unit, price)] if its_unit == unit => amount(price),
        _ => None,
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

    fn product(prices: &[(&str, &str)]) -> Product {
        let own = |(unit, price): &(&str, &str)| ((*unit).to_owned(), (*price).to_owned());
        Product {
            usage: "BoxUsage:x".to_owned(),
            server_type: None,
            prices: prices.iter().map(own).collect(),
        }
    }

    #[test]
    fn only_one_price_is_a_price() {
        let one = product(&[("Hrs", "0.0104000000")]);
        assert_eq!(single([&one].into_iter(), "Hrs"), Some(10_400_000_000));
        assert_eq!(single([&one, &one].into_iter(), "Hrs"), None);
        assert_eq!(single([].into_iter(), "Hrs"), None);
        for wrong in [
            &[("Hrs", "0.0000000000")][..],
            &[("Hrs", "0")],
            &[("Hrs", "")],
            &[("Hrs", "-1")],
            &[("Hrs", "1e3")],
            &[("Quantity", "0.0104")],
            &[("Hrs", "0.01"), ("Hrs", "0.02")],
            &[],
        ] {
            assert_eq!(
                single([&product(wrong)].into_iter(), "Hrs"),
                None,
                "{wrong:?}"
            );
        }
    }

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
            rest: 5_000_000_001,
            types: BTreeMap::from([("t3.micro".to_owned(), price)]),
        };
        let offers = prices.offers();
        assert_eq!(offers.len(), 2);
        for offer in offers {
            assert_eq!(offer.price_per_hour, Usd::from_micros(15_401));
        }
        assert_eq!(prices.most("t3.micro").as_deref(), Some("0.010400000000"));
        assert_eq!(prices.most("t3.nano"), None);
    }
}
