//! AWS's public price list: asking for the products that a few filters leave, and reading their prices.

use anyrig_types::money::Usd;
use serde_json::{Value, json};

use crate::{
    call::Caller,
    refused::{Refused, unreadable},
};

/// The one list of prices for all regions, and where it is asked.
const PLACE: (&str, &str) = ("us-east-1", "pricing");
const PRODUCTS: &str = "AWSPriceListService.GetProducts";
const PAGES: usize = 200;

/// The parts of a dollar in which prices are added up. The list has ten decimals.
pub(super) const DOLLAR: u64 = 1_000_000_000_000;

pub(crate) fn amount(text: &str) -> Option<u64> {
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

/// An amount in these parts, rounded up.
pub(crate) fn usd(parts: u64) -> Usd {
    Usd::from_micros(parts.div_ceil(DOLLAR / 1_000_000))
}

impl Caller {
    /// Whether this login may ask for prices, with the smallest question that shows it. A start asks for them
    /// first, so a login without that right starts nothing.
    pub(crate) async fn may_ask_for_prices(&self, region: &str) -> Result<(), Refused> {
        let filters = [("regionCode", region), ("volumeApiName", "gp3")];
        let mut asked = question("AmazonEC2", &filters);
        asked["MaxResults"] = json!(1);
        self.json(PLACE, PRODUCTS, &asked).await.map(drop)
    }

    /// Every product in the price list that these filters leave.
    pub(super) async fn products(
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
pub(super) struct Product {
    pub(super) usage: String,
    pub(super) server_type: Option<String>,
    /// The unit and the amount of every price on demand that it has.
    prices: Vec<(String, String)>,
    /// From how much on each of these prices holds, where a price falls with the amount.
    from: Vec<Option<u64>>,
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
        let (mut prices, mut from) = (Vec::new(), Vec::new());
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
                let begin = price.get("beginRange").and_then(Value::as_str);
                from.push(begin.and_then(|begin| begin.parse().ok()));
            }
        }
        Some(Self {
            usage: word("usagetype")?,
            server_type: word("instanceType"),
            prices,
            from,
        })
    }
}

/// The one price of all these products. None when there is another number of them, or it is nothing.
pub(super) fn single<'a>(products: impl Iterator<Item = &'a Product>, unit: &str) -> Option<u64> {
    let prices: Vec<_> = products.flat_map(|product| &product.prices).collect();
    match prices.as_slice() {
        [(its_unit, price)] if its_unit == unit => amount(price),
        _ => None,
    }
}

/// The steps of a price that falls with the amount: from how much on, and the price. Empty when they cannot be
/// told apart, when the first one does not begin at nothing, or when one of them is no price.
pub(super) fn steps<'a>(
    products: impl Iterator<Item = &'a Product>,
    unit: &str,
) -> Vec<(u64, u64)> {
    let mut steps = Vec::new();
    for product in products {
        for ((its_unit, price), from) in product.prices.iter().zip(&product.from) {
            match (its_unit == unit, from, amount(price)) {
                (true, Some(from), Some(price)) => steps.push((*from, price)),
                _ => return Vec::new(),
            }
        }
    }
    steps.sort_unstable();
    let is_clear = steps.windows(2).all(|two| two[0].0 < two[1].0);
    if steps.first().is_some_and(|(from, _)| *from == 0) && is_clear {
        steps
    } else {
        Vec::new()
    }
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
            from: vec![Some(0); prices.len()],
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
    fn steps_that_cannot_be_told_apart_are_no_price() {
        let steps_of = |all: &[(&str, &str, Option<u64>)]| {
            let prices: Vec<_> = all.iter().map(|(unit, usd, _)| (*unit, *usd)).collect();
            let mut one = product(&prices);
            one.from = all.iter().map(|(_, _, from)| *from).collect();
            steps([&one].into_iter(), "GB")
        };
        let two = [("GB", "0.09", Some(0)), ("GB", "0.085", Some(10240))];
        assert_eq!(
            steps_of(&two),
            [(0, 90_000_000_000), (10240, 85_000_000_000)]
        );
        for wrong in [
            &[("GB", "0.09", Some(0)), ("GB", "0.05", Some(0))][..],
            &[("GB", "0.09", Some(5))],
            &[("GB", "0.09", None)],
            &[("Hrs", "0.09", Some(0))],
            &[("GB", "0", Some(0))],
            &[],
        ] {
            assert_eq!(steps_of(wrong), [], "{wrong:?}");
        }
    }
}
