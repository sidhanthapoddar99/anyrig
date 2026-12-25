//! The types with their prices, and whether anybody would bid for one.

use std::path::Path;

use anyrig_provider_contract::{Failure, Offer};
use anyrig_types::money::Usd;
use jiff::SignedDuration;
use serde::Deserialize;

use crate::{
    console::{call::Caller, paths},
    offer::{
        price::per_block,
        types::{COUNTS, Rig},
    },
    rental::sdl::{ANYWHERE, screening},
};

#[derive(Deserialize)]
struct Screened {
    providers: Vec<Bidder>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bidder {
    is_audited: bool,
    available_gpus: u32,
    is_not_bidding: Option<bool>,
}

impl Caller {
    /// What can be rented there. A list that was asked for within this time is good enough.
    pub(crate) async fn offers(
        &self,
        folder: &Path,
        region: &str,
        moment: SignedDuration,
    ) -> Result<Vec<Offer>, Failure> {
        let catalog = self.catalog_within(folder, moment).await?;
        catalog.knows(region)?;
        let mut offers: Vec<Offer> = catalog.cpu_offers(region).collect();
        if region == ANYWHERE {
            for card in &catalog.gpus {
                let counts = COUNTS.into_iter().filter(|count| *count <= card.free);
                let rigs = counts.map(|count| Rig::gpu(count, card.gpu.clone()));
                offers.extend(rigs.filter_map(|rig| catalog.offer(&rig, region)));
            }
            return Ok(offers);
        }
        // The list says nothing about one region, so each card is asked for there, a few at once.
        let rigs: Vec<Rig> = catalog
            .gpus
            .iter()
            .map(|card| Rig::gpu(1, card.gpu.clone()))
            .collect();
        for some in rigs.chunks(4) {
            let free = |at: usize| {
                let catalog = &catalog;
                async move {
                    let Some(rig) = some.get(at) else {
                        return Ok(None);
                    };
                    let Some(offer) = catalog.offer(rig, region) else {
                        return Ok(None);
                    };
                    let has = self.has_bidder(rig, region, offer.price_per_hour).await?;
                    Ok::<_, Failure>(has.then_some(offer))
                }
            };
            let (a, b, c, d) = tokio::try_join!(free(0), free(1), free(2), free(3))?;
            offers.extend([a, b, c, d].into_iter().flatten());
        }
        Ok(offers)
    }

    /// Whether a signed provider would bid for exactly this machine there.
    ///
    /// Some providers do not say the memory of a card. Where nobody is found by it, the model alone is asked
    /// for, and the bids decide later, because the document names the memory in any case.
    pub(crate) async fn has_bidder(
        &self,
        rig: &Rig,
        region: &str,
        price: Usd,
    ) -> Result<bool, Failure> {
        let Some(amount) = per_block(price) else {
            return Ok(false);
        };
        let by_memory: &[bool] = if rig.gpus.is_some() {
            &[true, false]
        } else {
            &[true]
        };
        for by_memory in by_memory {
            let asked = screening(rig, region, amount, *by_memory);
            let said: Screened = self.ask_openly(paths::SCREENING, Some(&asked)).await?;
            let needed = rig.gpus.as_ref().map_or(0, |(count, _)| *count);
            let fits = |one: &Bidder| {
                one.is_audited && one.available_gpus >= needed && one.is_not_bidding != Some(true)
            };
            if said.providers.iter().any(fits) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
