//! What a start leaves to the person: the size of the disk, a bid, and the most that an hour may cost. A start without
//! any of it asks nothing more than before.

use anyrig_provider_contract::{Failure, FailureKind, Order};
use anyrig_types::server::Capacity;

use crate::{Aws, price::DISK, refused::Refused};

/// The largest disk of this kind that every region takes, in GB.
const LARGEST: u64 = 16 * 1024;

pub(crate) fn no_price(server_type: &str, region: &str) -> Failure {
    let why = format!("{server_type} has no single price in {region}");
    Failure::new(FailureKind::WrongRegion, why)
}

fn refuse(why: String, fix: &str) -> Refused {
    Failure::new(FailureKind::Unsupported, why)
        .with_fix(fix)
        .into()
}

impl Aws {
    /// The size of the disk in GB, and the most for the server alone when the person made a bid.
    ///
    /// What was set aside for a start counts the usual disk. A larger one is started only when somebody agreed to
    /// what an hour with it costs, because nobody would see the difference before the bill.
    pub(crate) async fn wished(
        &self,
        order: &Order,
        least: u64,
    ) -> Result<(u64, Option<String>), Refused> {
        let wishes = &order.wishes;
        let disk = wishes.disk_gib.map_or(DISK.max(least), u64::from);
        if disk < least {
            let why = format!("The image needs a disk of {least} GB, and asked was {disk} GB");
            return Err(refuse(why, "Ask for a larger disk, or for none"));
        }
        if disk == 0 || disk > LARGEST {
            let why = format!("AWS has no disk of {disk} GB for every region");
            return Err(refuse(why, "Ask for 1 to 16384 GB"));
        }
        if wishes.bid.is_some() && order.capacity != Capacity::Spot {
            let why = "Only a Spot server has a bid, and this one is on demand".to_owned();
            return Err(refuse(why, "Start it as Spot, or leave the bid out"));
        }
        if disk > DISK && wishes.most_per_hour.is_none() {
            let why = format!(
                "A disk of {disk} GB costs more than the {DISK} GB in the price, and nobody agreed to that"
            );
            return Err(refuse(why, "Say what an hour may cost at most"));
        }
        if wishes.bid.is_none() && wishes.most_per_hour.is_none() {
            return Ok((disk, None));
        }
        let region = order.region.as_str();
        let prices = self.caller.prices_of(region, &order.server_type).await?;
        let whole = prices.whole(&order.server_type, disk);
        let whole = whole.ok_or_else(|| no_price(&order.server_type, region))?;
        // Spot is never paid higher than on demand, so a higher bid is that price.
        let cost = wishes.bid.map_or(whole, |bid| bid.min(whole));
        if let Some(most) = wishes.most_per_hour
            && cost > most
        {
            let why = format!(
                "An hour of {} with a disk of {disk} GB can cost {cost} in {region}, and agreed was {most}",
                order.server_type
            );
            return Err(refuse(
                why,
                "Look at the price again, and agree to it or take a smaller one",
            ));
        }
        let bid = wishes.bid.map(|bid| {
            let most = prices.bid(&order.server_type, disk, bid);
            most.ok_or_else(|| {
                let why = format!(
                    "A bid of {bid} for an hour is used up by the disk and the address, and leaves nothing for \
                     the server"
                );
                refuse(why, "Bid more")
            })
        });
        Ok((disk, bid.transpose()?))
    }
}
