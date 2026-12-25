//! What a start needs, before anything holds money.

use std::path::Path;

use anyrig_provider_contract::{Failure, FailureKind, Keys, Order};
use anyrig_types::{money::Usd, server::Capacity};
use serde::Deserialize;
use serde_json::json;

use crate::{
    console::{
        call::Caller,
        paths,
        refused::{plain, unreadable},
    },
    offer::{price::per_block, types::Rig},
    rental::{
        limit,
        sdl::{SEALED, definition},
    },
};

/// What is asked for, once it is certain that it can be.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub(crate) rig: Rig,
    /// The whole hours from the start of the lease after which the Console closes it.
    pub(crate) hours: u32,
    /// The most that a block may cost, in coins.
    pub(crate) amount: u64,
    /// The most that an hour may cost.
    pub(crate) price: Usd,
    /// The same until the end that was asked for.
    pub(crate) most: Usd,
}

#[derive(Deserialize)]
struct Checked {
    valid: bool,
    errors: Vec<Wrong>,
}

#[derive(Deserialize)]
struct Wrong {
    path: String,
    message: String,
}

fn unsupported(why: impl Into<String>, fix: &str) -> Failure {
    Failure::new(FailureKind::Unsupported, why).with_fix(fix)
}

/// What Akash cannot do for this order, each with a reason of its own. It asks nobody.
fn cannot(order: &Order, rig: Option<&Rig>) -> Vec<Failure> {
    let mut all = Vec::new();
    if order.capacity == Capacity::Spot {
        all.push(unsupported("Akash has no Spot", "Leave Spot out"));
    }
    if order.wishes.image.is_some() {
        all.push(unsupported(
            "anyrig starts a server on Akash only with its own image",
            "Leave the image out",
        ));
    }
    match rig {
        None => all.push(unsupported(
            format!("Akash has no type {:?} here", order.server_type),
            "Look at the types: anyrig types",
        )),
        Some(rig) => {
            let has = rig.size.disk_gib;
            if order.wishes.disk_gib.is_some_and(|wanted| wanted > has) {
                all.push(unsupported(
                    format!(
                        "{} has a disk of {has} GiB on Akash, and no larger one",
                        rig.name()
                    ),
                    "Choose a larger type",
                ));
            }
        }
    }
    all
}

impl Caller {
    /// Works out what to ask for. Every reason against it that can be found at once is named.
    pub(crate) async fn plan(&self, folder: &Path, order: &Order) -> Result<Plan, Vec<Failure>> {
        let now = self.clock.now();
        let rig = Rig::read(&order.server_type);
        let mut all = cannot(order, rig.as_ref());
        let hours = limit::for_start(order.end, now).map_err(|why| all.push(why));
        let (Some(rig), Ok(hours)) = (rig, hours) else {
            return Err(all);
        };
        let catalog = match self.catalog(folder).await {
            Ok(catalog) => catalog,
            Err(why) => {
                all.push(why.into());
                return Err(all);
            }
        };
        all.extend(catalog.knows(&order.region).err());
        let Some(price) = catalog.price(&rig) else {
            all.push(Failure::new(
                FailureKind::NoCapacity,
                format!(
                    "Nobody on Akash has {} free right now, or nobody says its price",
                    rig.name()
                ),
            ));
            return Err(all);
        };
        // The price is a limit for the bids. So what a person agreed to becomes the limit, and a start can
        // never cost more than that.
        let wishes = [order.wishes.bid, order.wishes.most_per_hour];
        let price = wishes.into_iter().flatten().fold(price, Usd::min);
        let most = price.per_hour_for(order.end.duration_since(now));
        let (Some(amount), Some(most)) = (per_block(price), most) else {
            all.push(unsupported(
                format!("{price} an hour is less than Akash can count"),
                "Allow a higher price",
            ));
            return Err(all);
        };
        if all.is_empty() {
            Ok(Plan {
                rig,
                hours,
                amount,
                price,
                most,
            })
        } else {
            Err(all)
        }
    }

    /// Whether this start would work, without making anything.
    pub(crate) async fn try_start(&self, folder: &Path, order: &Order) -> Result<(), Vec<Failure>> {
        let plan = match self.plan(folder, order).await {
            Ok(plan) => plan,
            Err(all) => return Err(all),
        };
        let (paid, slow, document, bidder) = tokio::join!(
            self.can_pay(plan.most),
            self.blocks_are_slow_enough(folder),
            self.check(&plan, order),
            self.has_bidder(&plan.rig, &order.region, plan.price),
        );
        let mut all: Vec<Failure> = [paid, slow].into_iter().filter_map(Result::err).collect();
        all.extend(document.err().unwrap_or_default());
        match bidder {
            Ok(true) => {}
            Ok(false) => all.push(Failure::new(
                FailureKind::NoCapacity,
                format!(
                    "No signed provider in {} would bid for {} right now",
                    order.region,
                    plan.rig.name()
                ),
            )),
            Err(why) => all.push(why),
        }
        // One missing login is one reason, however many questions it stopped.
        let mut each: Vec<Failure> = Vec::new();
        for why in all {
            if !each.contains(&why) {
                each.push(why);
            }
        }
        if each.is_empty() { Ok(()) } else { Err(each) }
    }

    /// Has the Console read the document, which keeps nothing of it. The key in it opens nothing, because a
    /// check needs none that does.
    async fn check(&self, plan: &Plan, order: &Order) -> Result<(), Vec<Failure>> {
        let keys = Keys {
            login: order.keys.login.clone(),
            host: "made with the start".to_owned(),
        };
        let document = definition(&plan.rig, &order.region, plan.amount, &keys);
        let body = json!({ "data": { "definition": document, "secretEnv": [SEALED] } });
        let said: Checked = self
            .ask_with(paths::VALIDATE, &body)
            .await
            .map_err(|why| vec![why.into()])?;
        if said.valid {
            return Ok(());
        }
        let mut all: Vec<Failure> = said
            .errors
            .iter()
            .map(|wrong| {
                let why = plain(&format!("{}: {}", wrong.path, wrong.message), None);
                unsupported(
                    format!("Akash's Console does not take the server's description: {why}"),
                    "Update anyrig: anyrig update",
                )
            })
            .collect();
        if all.is_empty() {
            all.push(unreadable(
                paths::VALIDATE,
                "it refuses and gives no reason",
            ));
        }
        Err(all)
    }
}
