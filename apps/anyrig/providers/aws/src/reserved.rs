//! What the account has already paid for. anyrig looks at it and never buys, changes or gives back any of it: no call
//! that does so stands anywhere in this crate.
//!
//! A cap counts the full price on demand all the same, because somebody else can use a place up at the same moment, and
//! only the bill says at last what was covered.

use anyrig_http::Answer;
use anyrig_provider_contract::Reservation;
use anyrig_types::money::Usd;
use jiff::Timestamp;
use roxmltree::Node;
use serde_json::{Value, json};

use crate::{
    call::{Caller, filters, known},
    refused::{Refused, unreadable},
    request::{Call, host},
    xml::{self, Unreadable},
};

const PLANS: &str = "savingsplans:DescribeSavingsPlans";
const PAGES: usize = 50;

impl Caller {
    /// Places that are held in this region, types that were paid for ahead there, and plans that work there.
    pub(crate) async fn reservations(&self, region: &str) -> Result<Vec<Reservation>, Refused> {
        let region = known(region)?;
        let active = || filters(&[("state", &["active"])]);
        let (places, ahead, plans) = tokio::try_join!(
            self.all(region, "DescribeCapacityReservations", active(), |root| {
                let items = xml::items(root, "capacityReservationSet")?;
                items.into_iter().map(|item| place(item, region)).collect()
            }),
            self.all(region, "DescribeReservedInstances", active(), |root| {
                let items = xml::items(root, "reservedInstancesSet")?;
                items.into_iter().map(|item| ahead(item, region)).collect()
            }),
            self.plans(region),
        )?;
        Ok(places.into_iter().chain(ahead).chain(plans).collect())
    }

    /// The plans have one place for all regions, and a path in place of a target.
    async fn plans(&self, region: &str) -> Result<Vec<Reservation>, Refused> {
        let mut all = Vec::new();
        let mut asked = json!({ "states": ["active"] });
        for _ in 0..PAGES {
            let (host, signed_for) = host("savingsplans", region);
            let mut call = Call::new("POST", host, (signed_for, "savingsplans"), PLANS);
            call.path = "/DescribeSavingsPlans".to_owned();
            call.headers = vec![("content-type", "application/json".to_owned())];
            call.body = asked.to_string().into_bytes();
            let answer: Answer = self.send(&call).await?;
            let answer: Value = answer
                .json()
                .map_err(|e| unreadable(PLANS, &e.to_string()))?;
            let page = answer.get("savingsPlans").and_then(Value::as_array);
            for one in page.ok_or_else(|| unreadable(PLANS, "it has no savingsPlans"))? {
                let plan = plan(one).map_err(|why| unreadable(PLANS, &why))?;
                // One without a region works in all of them.
                if plan.region.as_deref().is_none_or(|its| its == region) {
                    all.push(plan);
                }
            }
            let next = answer.get("nextToken").and_then(Value::as_str);
            let Some(next) = next.filter(|next| !next.is_empty()) else {
                return Ok(all);
            };
            asked["nextToken"] = json!(next);
        }
        Err(unreadable(PLANS, "it never ends"))
    }
}

fn count(item: Node<'_, '_>, name: &str) -> Result<u32, Unreadable> {
    let text = xml::needed(item, name)?;
    text.parse().map_err(|_| format!("its {name} is {text}"))
}

/// A time that may be missing, but never one that cannot be read.
fn end(text: Option<&str>) -> Result<Option<Timestamp>, Unreadable> {
    let read = |text: &str| text.parse().map_err(|_| format!("an end in it is {text}"));
    text.map(read).transpose()
}

/// It bills the price on demand with and without a server in it.
fn place(item: Node<'_, '_>, region: &str) -> Result<Reservation, Unreadable> {
    let all = count(item, "totalInstanceCount")?;
    let free = count(item, "availableInstanceCount")?;
    Ok(Reservation {
        id: xml::needed(item, "capacityReservationId")?.to_owned(),
        kind: "capacity reservation".to_owned(),
        region: Some(region.to_owned()),
        server_type: Some(xml::needed(item, "instanceType")?.to_owned()),
        count: Some(all),
        used: all.checked_sub(free),
        ends: end(xml::text(item, "endDate"))?,
        price_per_hour: None,
    })
}

/// How much of it is used stands only in the bill, and asking for that costs money.
fn ahead(item: Node<'_, '_>, region: &str) -> Result<Reservation, Unreadable> {
    Ok(Reservation {
        id: xml::needed(item, "reservedInstancesId")?.to_owned(),
        kind: "reserved instance".to_owned(),
        region: Some(region.to_owned()),
        server_type: Some(xml::needed(item, "instanceType")?.to_owned()),
        count: Some(count(item, "instanceCount")?),
        used: None,
        ends: end(xml::text(item, "end"))?,
        price_per_hour: None,
    })
}

/// A plan is a promise to pay so much in each hour, for whatever fits it. So the price is that of the plan, and it
/// names no type.
fn plan(one: &Value) -> Result<Reservation, Unreadable> {
    let word = |name: &str| {
        let word = one.get(name).and_then(Value::as_str);
        word.filter(|word| !word.is_empty())
    };
    let family = word("ec2InstanceFamily").map(|family| format!(" for {family}"));
    let hour = word("commitment").filter(|_| word("currency") == Some("USD"));
    Ok(Reservation {
        id: word("savingsPlanId")
            .ok_or("a plan in it has no ID")?
            .to_owned(),
        kind: format!("savings plan{}", family.unwrap_or_default()),
        region: word("region").map(str::to_owned),
        server_type: None,
        count: None,
        used: None,
        ends: end(word("end"))?,
        price_per_hour: hour.and_then(dollars),
    })
}

/// The amount may have more decimals than fit, and then it is rounded up.
fn dollars(text: &str) -> Option<Usd> {
    crate::price::amount(text).map(crate::price::usd)
}
