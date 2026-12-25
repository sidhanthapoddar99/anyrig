//! The one type that a need comes to.

use std::time::Duration;

use anyrig_lifecycle::Lifecycle;
use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
};

use crate::{
    need::Need,
    reserved::{self, Covered, Paid},
    whose::Place,
};

/// Where a need is looked for, and the request key that the start has.
pub struct Wish<'a> {
    pub need: &'a Need,
    /// The login that pays.
    pub profile: &'a str,
    pub region: &'a str,
    pub capacity: Capacity,
    /// How many servers start together. A place that is free for only some of them makes the others dearer.
    pub servers: u32,
    pub key: Option<&'a str>,
}

/// The type that a need comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub server_type: String,
    /// Why it is this one, for the person who asked.
    pub says: String,
}

/// The cheapest type that certainly has all of it, and before it one that certainly gets a free place in what the
/// account pays for already. When the request key has a server already, and that one has it too, it is that server's
/// type, so that a request that comes again is the same request.
pub async fn cheapest(life: &Lifecycle<'_>, wish: Wish<'_>) -> Result<Choice, Refusal> {
    let mut offers = anyrig_lifecycle::offers(life.provider, wish.region, life.config).await?;
    let known = offers.len();
    offers.retain(|offer| {
        offer.capacity == wish.capacity && wish.need.fits(&offer.specs, offer.price_per_hour)
    });
    offers.sort_by(|a, b| {
        let by_price = a.price_per_hour.cmp(&b.price_per_hour);
        by_price.then_with(|| a.server_type.cmp(&b.server_type))
    });
    if let Some(key) = wish.key {
        let open = life.store.list(true)?.sound;
        let its = open.iter().filter(|record| record.requester == *life.node);
        let mut its = its.filter_map(|record| record.server());
        let its = its.find(|server| server.request.as_ref().is_some_and(|its| its.key == key));
        if let Some(server) = its
            && offers
                .iter()
                .any(|offer| offer.server_type == server.server_type)
        {
            let server_type = server.server_type.clone();
            return Ok(Choice {
                says: format!(
                    "this request key has a server already, and its type is {server_type}"
                ),
                server_type,
            });
        }
    }
    let (region, need) = (wish.region, wish.need.text());
    let Some(first) = offers.first() else {
        let how = match wish.capacity {
            Capacity::OnDemand => "on demand",
            Capacity::Spot => "as spot",
        };
        return Err(Refusal::new(
            Cause::WrongRegion,
            format!("None of the {known} offers in {region} is certain to have {need} {how}"),
            "Ask for less, or look in another region: anyrig types --region <region>",
        ));
    };
    // What has a free place there adds nothing to what the account pays anyway.
    let place = Place {
        // This decides about money, so the answer that somebody else got a while ago is not good enough.
        fresh: Duration::ZERO,
        ..Place::of_a_start(life, wish.profile, region, reserved::LIST)
    };
    let paid = Paid::of(life, &place, wish.capacity)?.unwrap_or_default();
    let has_place = offers.iter().find_map(|offer| {
        let its = paid.covers(&offer.server_type, wish.servers);
        let by = its.by.filter(|_| its.covered == Covered::Yes)?;
        Some((offer, by))
    });
    let (server_type, says) = match has_place {
        Some((offer, by)) if offer.server_type != first.server_type => {
            let says = format!(
                "{} has a free place in your {} {}, which you pay for already, so it goes before {}, the \
                 cheapest type in {region} with {need}. The caps still count its full price",
                offer.server_type, by.kind, by.id, first.server_type
            );
            (&offer.server_type, says)
        }
        _ => {
            let its = &first.server_type;
            (
                its,
                format!("{its} is the cheapest type in {region} with {need}"),
            )
        }
    };
    Ok(Choice {
        server_type: server_type.clone(),
        says,
    })
}
