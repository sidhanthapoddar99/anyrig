//! What a start needs to know before anything exists at Azure.

use anyrig_provider_contract::{Failure, FailureKind, Order};
use anyrig_types::server::Capacity;
use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::Timestamp;
use serde_json::Value;

use crate::{
    call::Caller,
    group::region,
    price::DISK,
    quota::{another, has_room},
    schedule::holds,
    size::{Size, is_size},
};

/// Azure takes at most 64 KiB of this text, counted after its encoding.
const MOST_BOOT: usize = 64 << 10;

/// What was found out before anything is made.
pub(super) struct Plan {
    pub(super) image: Value,
    pub(super) disk_gib: u32,
}

pub(super) fn unsupported(why: impl Into<String>, fix: &str) -> Failure {
    Failure::new(FailureKind::Unsupported, why).with_fix(fix)
}

/// What can be told from the order alone.
pub(super) fn can_be_asked(order: &Order, now: Timestamp) -> Result<(), Failure> {
    region(&order.region)?;
    if !is_size(&order.server_type) {
        let why = format!("{:?} is no size of a server at Azure", order.server_type);
        return Err(Failure::new(FailureKind::WrongRegion, why)
            .with_fix("Give one such as Standard_D2s_v5: anyrig types"));
    }
    holds(order.end, now)?;
    if order.wishes.bid.is_some() {
        return Err(unsupported(
            "Azure's Spot is started without a bid: it never costs more than the price on demand, and it is \
             never taken away for its price",
            "Leave the bid out",
        ));
    }
    if STANDARD.encode(&order.boot).len() > MOST_BOOT {
        return Err(unsupported(
            "What the server has to do at its first boot is longer than the 64 KiB that Azure takes",
            "Report it, because anyrig writes this text itself",
        ));
    }
    Ok(())
}

impl Caller {
    /// Whether such a server could be started right now. It changes nothing and names every reason that it
    /// finds.
    pub(crate) async fn try_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        if let Err(why) = can_be_asked(order, self.clock.now()) {
            return Err(vec![why]);
        }
        if let Err(why) = self.account().await {
            // Without a login every other question would only bring the same answer again.
            return Err(vec![why.into()]);
        }
        let (enabled, services, rights, plan) = tokio::join!(
            self.is_enabled(),
            self.has_services(),
            self.has_rights(),
            self.plan(order),
        );
        let mut all: Vec<Failure> = Vec::new();
        let found = [enabled.err(), services.err(), rights.err(), plan.err()];
        for why in found.into_iter().flatten() {
            if !all.contains(&why) {
                all.push(why);
            }
        }
        if all.is_empty() { Ok(()) } else { Err(all) }
    }

    /// The size, its image, its price and the room for it.
    pub(super) async fn plan(&self, order: &Order) -> Result<Plan, Failure> {
        let (sizes, usages, prices) = tokio::try_join!(
            self.sizes(&order.region),
            self.usages(&order.region),
            self.prices(&order.region),
        )?;
        let (name, place) = (&order.server_type, &order.region);
        let size = sizes.iter().find(|size| size.name == *name);
        let size = size.ok_or_else(|| {
            let why = format!("Azure has no {name} in {place}");
            Failure::new(FailureKind::WrongRegion, why)
        })?;
        let instead = |failure: Failure| match another(&prices, &usages, size, order.capacity) {
            Some(name) => {
                failure.with_fix(format!("{name} has at least the same and has room here"))
            }
            None => failure,
        };
        if let Some(why) = &size.barred {
            let why = format!("{name} cannot be started in {place}: {why}");
            return Err(instead(Failure::new(FailureKind::WrongRegion, why)));
        }
        if order.capacity == Capacity::Spot && !size.spot {
            let why = format!("{name} has no Spot at Azure");
            return Err(Failure::new(FailureKind::WrongRegion, why)
                .with_fix("Start it on demand, or choose another size"));
        }
        has_room(&usages, size, order.capacity, place).map_err(instead)?;
        let disk_gib = order.wishes.disk_gib.unwrap_or(DISK).max(DISK);
        self.is_agreed(order, prices.most(name, disk_gib), disk_gib)?;
        Ok(Plan {
            image: self.image_of(order, size, disk_gib).await?,
            disk_gib,
        })
    }

    /// Refuses a server that would cost more than somebody agreed to. The offers have the usual disk in their
    /// price, so a larger one needs a limit that covers it.
    fn is_agreed(
        &self,
        order: &Order,
        most: Option<anyrig_types::money::Usd>,
        disk_gib: u32,
    ) -> Result<(), Failure> {
        let name = &order.server_type;
        let Some(most) = most else {
            let why = format!("Nobody can tell what {name} with a disk of {disk_gib} GiB costs");
            return Err(unsupported(why, "Choose another size or a smaller disk"));
        };
        match order.wishes.most_per_hour {
            Some(limit) if most > limit => Err(unsupported(
                format!("{name} costs {most} an hour now, and {limit} was agreed to"),
                "Ask for the price again, then start it",
            )),
            None if disk_gib > DISK => Err(unsupported(
                format!(
                    "A disk of {disk_gib} GiB costs more than the price that was shown, {most} an hour in all"
                ),
                "Leave the size of the disk out",
            )),
            _ => Ok(()),
        }
    }

    async fn image_of(&self, order: &Order, size: &Size, disk_gib: u32) -> Result<Value, Failure> {
        match &order.wishes.image {
            None => size.image(),
            Some(id) => self.own_image(id, size, &order.region, disk_gib).await,
        }
    }
}
