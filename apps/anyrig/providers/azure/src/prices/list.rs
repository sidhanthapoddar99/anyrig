//! Azure's public price list, and the one rule that takes a price from it.
//!
//! The list mixes Windows, reservations, older services and steps by amount under nearly the same names. A
//! price counts only when exactly one is left after all that does not fit is taken out. Nothing is guessed.

use anyrig_types::money::Usd;
use jiff::Timestamp;
use serde::Deserialize;

use crate::{
    call::{Caller, Sent},
    refused::{Refused, unreadable},
    value::{encode, path_at},
};

const HOST: &str = "prices.azure.com";
/// The version whose lines are documented together with the savings plans.
const START: &str = "/api/retail/prices?api-version=2023-01-01-preview&$filter=";
const PAGES: usize = 200;

/// The parts of a dollar in which prices are added up.
pub(crate) const DOLLAR: u64 = 1_000_000_000_000;
const PER_MICRO: u128 = 1_000_000;

/// One line of the list.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Line {
    pub(crate) currency_code: Option<String>,
    pub(crate) tier_minimum_units: Option<f64>,
    pub(crate) retail_price: Option<f64>,
    pub(crate) arm_region_name: Option<String>,
    pub(crate) effective_start_date: Option<Timestamp>,
    pub(crate) effective_end_date: Option<Timestamp>,
    pub(crate) meter_name: Option<String>,
    pub(crate) product_name: Option<String>,
    pub(crate) sku_name: Option<String>,
    pub(crate) unit_of_measure: Option<String>,
    #[serde(rename = "type")]
    pub(crate) kind: Option<String>,
    pub(crate) arm_sku_name: Option<String>,
    pub(crate) reservation_term: Option<String>,
    pub(crate) savings_plan: Option<Vec<Plan>>,
}

/// The price of an hour under a savings plan.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Plan {
    pub(crate) retail_price: Option<f64>,
    pub(crate) term: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    items: Vec<Line>,
    #[serde(default)]
    next_page_link: Option<String>,
}

impl Line {
    pub(crate) fn meter(&self) -> &str {
        self.meter_name.as_deref().unwrap_or_default()
    }

    pub(crate) fn product(&self) -> &str {
        self.product_name.as_deref().unwrap_or_default()
    }

    pub(crate) fn sku(&self) -> &str {
        self.sku_name.as_deref().unwrap_or_default()
    }

    /// The price for this unit, in parts of a dollar, when the line is in force now and is what everybody pays
    /// who has no contract. `None` for a price of zero too, because the list has such lines for what is not
    /// sold.
    pub(crate) fn price(&self, unit: &str, now: Timestamp) -> Option<u64> {
        let is_now = self.effective_start_date.is_some_and(|start| start <= now)
            && self.effective_end_date.is_none_or(|end| end > now);
        let fits = self.kind.as_deref() == Some("Consumption")
            && self.currency_code.as_deref() == Some("USD")
            && self.unit_of_measure.as_deref() == Some(unit);
        (is_now && fits).then(|| parts(self.retail_price?))?
    }

    /// The same for the first step of what is priced by amount.
    pub(crate) fn first_price(&self, unit: &str, now: Timestamp) -> Option<u64> {
        let is_first = self.tier_minimum_units == Some(0.0);
        is_first.then(|| self.price(unit, now))?
    }
}

/// An amount of dollars as the list writes it, in parts of a dollar.
pub(crate) fn parts(dollars: f64) -> Option<u64> {
    if !dollars.is_finite() || dollars <= 0.0 || dollars > 1_000_000.0 {
        return None;
    }
    let text = format!("{dollars:.12}");
    let (whole, part) = text.split_once('.')?;
    let whole: u64 = whole.parse().ok()?;
    let part: u64 = part.parse().ok()?;
    let all = whole.checked_mul(DOLLAR)?.checked_add(part)?;
    (all > 0).then_some(all)
}

/// In dollars, rounded up.
pub(crate) fn usd(parts: u128) -> Option<Usd> {
    let micros = u64::try_from(parts.div_ceil(PER_MICRO)).ok()?;
    Some(Usd::from_micros(micros))
}

/// The one price of all of these. Two different ones are none, because nobody could tell which it is.
pub(crate) fn single(prices: impl Iterator<Item = u64>) -> Option<u64> {
    let mut one = None;
    for price in prices {
        if one.is_some_and(|one| one != price) {
            return None;
        }
        one = Some(price);
    }
    one
}

impl Caller {
    /// Every line that this filter leaves, over all pages. The list is public, so no token goes with it.
    pub(crate) async fn lines(&self, filter: &str) -> Result<Vec<Line>, Refused> {
        let what = "show its price list";
        let mut path = format!("{START}{}", encode(filter));
        let mut all = Vec::new();
        for _ in 0..PAGES {
            let sent = Sent {
                method: "GET",
                host: HOST,
                path,
                headers: Vec::new(),
                body: Vec::new(),
                audience: None,
                what,
                is_once: false,
            };
            let page = self.send(sent).await?.json::<Page>();
            let page = page.map_err(|why| unreadable(what, &why.to_string()))?;
            all.extend(page.items);
            match page.next_page_link.filter(|next| !next.is_empty()) {
                None => return Ok(all),
                Some(next) => path = path_at(&next, HOST, what)?,
            }
        }
        Err(unreadable(what, "it has no end"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_taken_as_it_is_written() {
        assert_eq!(parts(0.096), Some(96_000_000_000));
        assert_eq!(parts(0.020266), Some(20_266_000_000));
        assert_eq!(usd(20_266_000_000), Some(Usd::from_micros(20_266)));
        assert_eq!(usd(1), Some(Usd::from_micros(1)));
        for wrong in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e9] {
            assert_eq!(parts(wrong), None, "{wrong}");
        }
        assert_eq!(single([5, 5].into_iter()), Some(5));
        assert_eq!(single([5, 6].into_iter()), None);
        assert_eq!(single([].into_iter()), None);
    }
}
