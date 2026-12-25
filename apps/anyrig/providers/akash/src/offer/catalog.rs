//! What can be started, and the most that it costs. All of it is public, and asked without the key.
//!
//! What is free changes by the minute, so the list is kept for ten of them and never called free after that.

use std::{collections::BTreeMap, path::Path};

use anyrig_base::files;
use anyrig_provider_contract::{Failure, FailureKind, More, Offer};
use anyrig_types::{money::Usd, server::Capacity};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{
    console::{call::Caller, refused::Refused},
    offer::{
        price::{ceiling, per_block},
        types::{CPUS, Gpu, Rig, Size},
    },
    rental::sdl::ANYWHERE,
};

pub(crate) const KEPT: SignedDuration = SignedDuration::from_mins(10);
/// Raised with each change of the file, so that an older one is asked for again.
pub(crate) const VERSION: u32 = 1;
const FILE: &str = "akash.json";
/// What a person is told of the machine, because nobody knows it before the bids.
const HOST: &str = "a stranger's machine, signed by Akash's auditor and chosen by its price";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Catalog {
    pub(crate) version: u32,
    pub(crate) at: Timestamp,
    /// Each region with the number of its providers that are online and signed.
    pub(crate) regions: BTreeMap<String, u64>,
    pub(crate) gpus: Vec<Card>,
    /// What the CPUs, the memory and the disk of a type cost in a month, in millionths of a dollar.
    pub(crate) rest: Vec<(Size, u64)>,
    /// What the Console puts into each new deployment.
    pub(crate) deposit: Usd,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Card {
    pub(crate) gpu: Gpu,
    /// The highest bid for one in an hour, in millionths of a dollar.
    pub(crate) hour: u64,
    /// The most that one machine has free.
    pub(crate) free: u32,
}

impl Catalog {
    /// The most that an hour of it costs. `None` when nobody gives a price, and never one for nothing.
    pub(crate) fn price(&self, rig: &Rig) -> Option<Usd> {
        let rest = self.rest.iter().find(|(size, _)| *size == rig.size)?.1;
        let gpus = match &rig.gpus {
            Some((count, gpu)) => {
                let card = self.gpus.iter().find(|card| card.gpu == *gpu)?;
                Some((*count, card.hour))
            }
            None => None,
        };
        let price = ceiling(gpus, rest)?;
        // Below the smallest coin a block there is no limit to give to the network.
        per_block(price).map(|_| price)
    }

    pub(crate) fn offer(&self, rig: &Rig, region: &str) -> Option<Offer> {
        Some(Offer {
            server_type: rig.name(),
            region: region.to_owned(),
            capacity: Capacity::OnDemand,
            price_per_hour: self.price(rig)?,
            specs: rig.specs(),
            as_of: self.at,
            more: More {
                // While the Console is down a server runs until its first deposit is used up.
                least: Some(self.deposit),
                host: Some(HOST.to_owned()),
                ..More::default()
            },
        })
    }

    pub(crate) fn knows(&self, region: &str) -> Result<(), Failure> {
        if region == ANYWHERE || self.regions.contains_key(region) {
            return Ok(());
        }
        let known: Vec<&str> = self.regions.keys().map(String::as_str).collect();
        Err(Failure::new(
            FailureKind::WrongRegion,
            format!("Akash has no region {region:?} right now"),
        )
        .with_fix(format!("Use {ANYWHERE}, or one of: {}", known.join(", "))))
    }

    pub(crate) fn cpu_offers(&self, region: &str) -> impl Iterator<Item = Offer> {
        CPUS.into_iter()
            .filter_map(move |cpus| self.offer(&Rig::cpu(cpus), region))
    }
}

impl Caller {
    /// The list: from the file while it is fresh, and from the Console otherwise.
    pub(crate) async fn catalog(&self, folder: &Path) -> Result<Catalog, Refused> {
        self.catalog_within(folder, KEPT).await
    }

    /// The same, where the file only counts while it is younger than this.
    pub(crate) async fn catalog_within(
        &self,
        folder: &Path,
        moment: SignedDuration,
    ) -> Result<Catalog, Refused> {
        let (file, now) = (folder.join(FILE), self.clock.now());
        let kept = files::read_private(&file).ok().flatten();
        let kept: Option<Catalog> = kept.and_then(|text| serde_json::from_slice(&text).ok());
        let is_fresh =
            |kept: &Catalog| kept.version == VERSION && kept.at <= now && now < kept.at + moment;
        if let Some(kept) = kept.filter(is_fresh) {
            return Ok(kept);
        }
        let catalog = self.ask_for_catalog(now).await?;
        // Without a file the next command asks again, and nothing else is lost.
        if files::private_folder(folder).is_ok()
            && let Ok(text) = serde_json::to_vec(&catalog)
        {
            let _ = files::write_private(&file, &text);
        }
        Ok(catalog)
    }
}
