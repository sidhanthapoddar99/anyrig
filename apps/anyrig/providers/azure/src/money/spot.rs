//! The Spot prices of the last months, from the Resource Graph.

use anyrig_provider_contract::{Failure, FailureKind, PricePoint};
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::{
    call::Caller,
    group::region,
    list::{parts, usd},
    refused::unreadable,
    size::is_size,
    value::{at, text},
};

/// The pages of a question to the Resource Graph.
const PAGES: usize = 50;

impl Caller {
    /// The Spot prices of the last three months, from the Resource Graph.
    pub(super) async fn spot_prices(
        &self,
        place: &str,
        size: &str,
        since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        let place = region(place)?;
        if !is_size(size) {
            let why = format!("{size:?} is no size of a server at Azure");
            return Err(Failure::new(FailureKind::WrongRegion, why));
        }
        let what = "show the Spot prices of the last weeks";
        let query = format!(
            "SpotResources | where type =~ 'microsoft.compute/skuspotpricehistory/ostype/location' \
             | where sku.name =~ '{size}' | where properties.osType =~ 'linux' | where location =~ '{place}' \
             | project prices = properties.spotPrices"
        );
        let path = "/providers/Microsoft.ResourceGraph/resources?api-version=2021-03-01";
        let mut points = Vec::new();
        let mut skip: Option<String> = None;
        for _ in 0..PAGES {
            let mut options = json!({ "resultFormat": "objectArray" });
            if let Some(skip) = &skip {
                options["$skipToken"] = json!(skip);
            }
            let body = json!({
                "subscriptions": [self.login.subscription],
                "query": query,
                "options": options,
            });
            let said = self.change("POST", path, Some(&body), what).await?.body;
            let rows = at(&said, "data").and_then(Value::as_array);
            let rows = rows.ok_or_else(|| unreadable(what, "it has no data"))?;
            for price in rows
                .iter()
                .filter_map(|row| row.get("prices")?.as_array())
                .flatten()
            {
                points
                    .push(point(price).ok_or_else(|| unreadable(what, "a price in it is broken"))?);
            }
            match text(&said, "$skipToken") {
                None | Some("") => {
                    points.retain(|point| point.at >= since);
                    points.sort_by_key(|point| point.at);
                    return Ok(points);
                }
                Some(next) => skip = Some(next.to_owned()),
            }
        }
        Err(unreadable(what, "its list has no end").into())
    }
}

fn point(price: &Value) -> Option<PricePoint> {
    let usd = usd(parts(at(price, "priceUSD")?.as_f64()?)?.into())?;
    let at = text(price, "effectiveDate")?;
    let at = at.parse::<Timestamp>().ok().or_else(|| {
        // Azure writes some of its times without a zone, and they are in UTC.
        let civil: jiff::civil::DateTime = at.parse().ok()?;
        jiff::tz::TimeZone::UTC.to_timestamp(civil).ok()
    })?;
    // Azure has one price for the whole region.
    Some(PricePoint {
        at,
        lowest: usd,
        highest: usd,
    })
}
