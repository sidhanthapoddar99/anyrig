//! Google's price list. It has no price for a type, only for a core, a gigabyte and a GPU, each with a sentence
//! that says what it is for.
//!
//! A price counts only when exactly one line of the list has these words for this region. Two lines are no price,
//! and never the cheaper one.

use anyrig_types::server::Capacity;
use serde::{Deserialize, Serialize};

use crate::call::{Caller, refused::Refused};

const HOST: &str = "cloudbilling.googleapis.com";
/// Compute Engine and Cloud Storage in Google's list of services.
pub(crate) const COMPUTE_ENGINE: &str = "6F81-5844-456A";
pub(crate) const CLOUD_STORAGE: &str = "95FF-2EF5-5EA1";
/// The parts of a dollar in which prices are added up. The list has nine decimals.
pub(crate) const DOLLAR: u64 = 1_000_000_000_000;
const NANO: u64 = DOLLAR / 1_000_000_000;

pub(crate) const HOUR: &str = "h";
pub(crate) const GIB_HOUR: &str = "GiBy.h";
pub(crate) const GIB_MONTH: &str = "GiBy.mo";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    #[serde(default)]
    description: String,
    #[serde(default)]
    category: Category,
    #[serde(default)]
    service_regions: Vec<String>,
    #[serde(default)]
    pricing_info: Vec<Pricing>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Category {
    #[serde(default)]
    usage_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pricing {
    effective_time: Option<jiff::Timestamp>,
    pricing_expression: Expression,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expression {
    #[serde(default)]
    usage_unit: String,
    #[serde(default)]
    tiered_rates: Vec<Tier>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tier {
    unit_price: Money,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Money {
    #[serde(default)]
    currency_code: String,
    /// Google writes this number as a text, and leaves it out when it is zero.
    units: Option<String>,
    nanos: Option<i64>,
}

/// One line of the list that may count in this region.
pub(crate) struct Sku {
    /// What it is for, without the place.
    pub(crate) words: String,
    capacity: Capacity,
    unit: String,
    /// In parts of a dollar. `None` when the line has no price that can be read.
    price: Option<u64>,
}

/// The price on demand and as Spot, in parts of a dollar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pair {
    pub(crate) demand: Option<u64>,
    pub(crate) spot: Option<u64>,
}

impl Pair {
    pub(crate) fn of(self, capacity: Capacity) -> Option<u64> {
        match capacity {
            Capacity::OnDemand => self.demand,
            Capacity::Spot => self.spot,
        }
    }
}

/// The words before the place: `E2 Instance Core` of `E2 Instance Core running in Americas`, and `Balanced PD
/// Capacity` of `Balanced PD Capacity in Frankfurt`.
fn words(description: &str) -> &str {
    let text = description.split(" running in ").next();
    let text = text.and_then(|text| text.split(" in ").next());
    text.unwrap_or(description).trim()
}

fn price(pricing: &[Pricing]) -> Option<(String, u64)> {
    let newest = pricing.iter().max_by_key(|one| one.effective_time)?;
    // The last step costs the most that anybody pays. The first one is often free.
    let price = &newest.pricing_expression.tiered_rates.last()?.unit_price;
    if price.currency_code != "USD" {
        return None;
    }
    let units: u64 = price.units.as_deref().unwrap_or("0").parse().ok()?;
    let nanos = u64::try_from(price.nanos.unwrap_or(0)).ok()?;
    let all = units
        .checked_mul(DOLLAR)?
        .checked_add(nanos.checked_mul(NANO)?)?;
    // A price of nothing is a mistake or a gift that ends.
    (all > 0).then(|| (newest.pricing_expression.usage_unit.clone(), all))
}

/// The one price for these words, in any of the ways in which Google may write them.
pub(crate) fn single(skus: &[Sku], capacity: Capacity, words: &[&str], unit: &str) -> Option<u64> {
    let is_it = |sku: &Sku| words.contains(&sku.words.as_str());
    single_where(skus, capacity, is_it, unit)
}

pub(crate) fn single_where(
    skus: &[Sku],
    capacity: Capacity,
    is_it: impl Fn(&Sku) -> bool,
    unit: &str,
) -> Option<u64> {
    let mut found = skus
        .iter()
        .filter(|sku| sku.capacity == capacity && is_it(sku));
    let one = found.next()?;
    if found.next().is_some() || one.unit != unit {
        return None;
    }
    one.price
}

/// Both prices of a part that a server is made of.
pub(crate) fn pair(skus: &[Sku], words: &str, unit: &str) -> Pair {
    let before = format!("Spot Preemptible {words}");
    let after = format!("{words} attached to Spot Preemptible VMs");
    Pair {
        demand: single(skus, Capacity::OnDemand, &[words], unit),
        spot: single(skus, Capacity::Spot, &[&before, &after], unit),
    }
}

impl Caller {
    /// Every line of a service's price list that counts in this region. The whole list comes over the line, and
    /// only these stay in memory.
    pub(crate) async fn skus(&self, service: &str, region: &str) -> Result<Vec<Sku>, Refused> {
        let path = format!("/v1/services/{service}/skus?pageSize=5000&currencyCode=USD");
        let right = "cloudbilling.services.skus.list";
        let mut all = Vec::new();
        self.pages(HOST, &path, right, |page| {
            let mut listed: Vec<Listed> = Vec::new();
            crate::call::lists::read_all(&page["skus"], right, &mut listed)?;
            all.extend(listed.iter().filter_map(|one| one.here(region)));
            Ok(())
        })
        .await?;
        Ok(all)
    }
}

impl Listed {
    fn here(&self, region: &str) -> Option<Sku> {
        let capacity = match self.category.usage_type.as_str() {
            "OnDemand" => Capacity::OnDemand,
            "Preemptible" => Capacity::Spot,
            _ => return None,
        };
        let regions = &self.service_regions;
        if !regions.iter().any(|one| one == region || one == "global") {
            return None;
        }
        let price = price(&self.pricing_info);
        let (unit, price) =
            price.map_or((String::new(), None), |(unit, price)| (unit, Some(price)));
        Some(Sku {
            words: words(&self.description).to_owned(),
            capacity,
            unit,
            price,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sku(description: &str, usage: &str, unit: &str, currency: &str, nanos: i64) -> Option<Sku> {
        let listed: Listed = serde_json::from_value(json!({
            "description": description,
            "category": {"usageType": usage},
            "serviceRegions": ["us-central1"],
            "pricingInfo": [{"effectiveTime": "2026-12-01T00:00:00Z", "pricingExpression": {
                "usageUnit": unit, "tieredRates": [
                    {"startUsageAmount": 0, "unitPrice": {"currencyCode": currency, "units": "0", "nanos": 0}},
                    {"startUsageAmount": 9, "unitPrice": {"currencyCode": currency, "units": "0", "nanos": nanos}}
                ]}}],
        }))
        .expect("a line");
        listed.here("us-central1")
    }

    #[test]
    fn only_one_sure_line_is_a_price() {
        let core = "E2 Instance Core running in Americas";
        let good = || sku(core, "OnDemand", "h", "USD", 21_811_590).expect("it counts");
        let ask = |skus: &[Sku]| pair(skus, "E2 Instance Core", HOUR).demand;
        assert_eq!(ask(&[good()]), Some(21_811_590_000));
        assert_eq!(ask(&[good(), good()]), None);
        assert_eq!(ask(&[]), None);
        for (unit, currency, nanos) in [("mo", "USD", 5), ("h", "EUR", 5), ("h", "USD", 0)] {
            let one = sku(core, "OnDemand", unit, currency, nanos).expect("it counts");
            assert_eq!(ask(&[one]), None, "{unit} {currency} {nanos}");
        }
        assert!(sku(core, "Commit1Yr", "h", "USD", 5).is_none());
        assert_eq!(
            words("Balanced PD Capacity in Frankfurt"),
            "Balanced PD Capacity"
        );
    }
}
