//! Where the machines stand, and whether one is about to be taken away. Vast.ai has no quotas, and it tells no
//! prices of before.

use std::collections::BTreeMap;

use anyrig_provider_contract::{
    Failure, FailureKind, Market, Notice, PricePoint, Quota, Region, Reservation,
};
use anyrig_types::server::Capacity;
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use crate::{VastAi, offers::ANY};

/// From when on the owner's date is a notice.
const SOON: SignedDuration = SignedDuration::from_hours(1);

fn cannot(why: &str) -> Failure {
    Failure::new(FailureKind::Unsupported, why)
}

#[async_trait]
impl Market for VastAi {
    /// The countries of the offers that are above the floor right now. The search shows a sample, so another
    /// country can have some too, and it can be asked for all the same.
    async fn regions(&self) -> Result<Vec<Region>, Failure> {
        let offers = self
            .caller
            .offered(self.floor, Capacity::OnDemand, None)
            .await?;
        let mut all = BTreeMap::new();
        for one in offers {
            all.entry(one.offer.region.clone()).or_insert(Region {
                country: Some(one.offer.region.clone()),
                name: one.offer.region,
                place: None,
                at: None,
                is_on: Some(true),
            });
        }
        let every = Region {
            name: ANY.to_owned(),
            place: Some("every country".to_owned()),
            country: None,
            at: None,
            is_on: Some(true),
        };
        Ok(std::iter::once(every).chain(all.into_values()).collect())
    }

    async fn quotas(&self, _region: &str) -> Result<Vec<Quota>, Failure> {
        Err(cannot("Vast.ai names no quota of an account"))
    }

    async fn reservations(&self, _region: &str) -> Result<Vec<Reservation>, Failure> {
        Err(cannot(
            "Vast.ai lists nothing that an account has paid ahead for, but the credit",
        ))
    }

    async fn price_history(
        &self,
        _region: &str,
        _server_type: &str,
        _since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        Err(cannot(
            "Vast.ai tells no prices of before, and each offer is there only for a while",
        ))
    }

    /// A rental that was outbid is taken, although it still exists and its disk bills on. Of one on demand it is
    /// known when the owner takes the machine back.
    async fn notice(&self, id: &str) -> Result<Notice, Failure> {
        let id = crate::instance::number(id)?;
        let Some(rental) = self.caller.rental(id).await? else {
            let why = format!("Vast.ai shows no rental {id}, and does not say why it went away");
            return Err(Failure::new(FailureKind::NoAnswer, why));
        };
        if rental.is_taken() {
            return Ok(Notice::Taken);
        }
        let now = self.caller.clock.now();
        let leaves = rental
            .until
            .filter(|until| until.duration_since(now) <= SOON);
        Ok(match leaves {
            Some(until) if !rental.is_there() && until <= now => Notice::Taken,
            Some(until) => Notice::Leaving { at: Some(until) },
            None => Notice::None,
        })
    }
}
