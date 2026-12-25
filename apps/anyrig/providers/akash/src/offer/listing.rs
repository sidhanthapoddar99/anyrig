//! Asking the Console what is free, what it goes for, and what the rest of a machine costs.

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    console::{
        call::Caller,
        paths,
        refused::{Refused, unreadable},
    },
    money::Funding,
    offer::{
        catalog::{Card, Catalog, VERSION},
        price::dollars,
        types::{COUNTS, CPUS, GIB, Gpu, Rig, Size, gib, is_model},
    },
    rental::sdl::ANYWHERE,
};

/// The most sizes that the Console prices in one question.
const SIZES: usize = 10;
const NVIDIA: &str = "nvidia";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Placement {
    regions: Vec<String>,
    #[serde(default)]
    region_provider_counts: BTreeMap<String, u64>,
    gpus: Vec<Vendor>,
}

#[derive(Deserialize)]
struct Vendor {
    vendor: String,
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    name: String,
    variants: Vec<Variant>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Variant {
    memory: Option<String>,
    max_node_free_units: u32,
}

#[derive(Deserialize)]
struct Bids {
    models: Vec<Bid>,
}

#[derive(Deserialize)]
struct Bid {
    vendor: String,
    model: String,
    ram: String,
    price: Option<Prices>,
}

#[derive(Deserialize)]
struct Prices {
    currency: String,
    max: f64,
}

#[derive(Deserialize)]
struct Estimate {
    spec: Spec,
    akash: f64,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
struct Spec {
    cpu: u64,
    memory: u64,
    storage: u64,
}

impl From<Size> for Spec {
    fn from(size: Size) -> Self {
        Self {
            cpu: u64::from(size.cpus) * 1000,
            memory: u64::from(size.memory_gib) * GIB,
            storage: u64::from(size.disk_gib) * GIB,
        }
    }
}

impl Caller {
    pub(crate) async fn ask_for_catalog(&self, now: Timestamp) -> Result<Catalog, Refused> {
        let (placement, bids, funding) = tokio::try_join!(
            self.ask_openly::<Placement>(paths::PLACEMENT, None),
            self.ask_openly::<Bids>(paths::GPU_PRICES, None),
            self.funding(),
        )?;
        let gpus = cards(&placement.gpus, &bids.models);
        let mut sizes: Vec<Size> = CPUS.into_iter().map(|cpus| Rig::cpu(cpus).size).collect();
        for card in &gpus {
            let counts = COUNTS.into_iter().filter(|count| *count <= card.free);
            sizes.extend(counts.map(|count| Rig::gpu(count, card.gpu.clone()).size));
        }
        sizes.sort_unstable();
        sizes.dedup();
        let counts = placement.region_provider_counts;
        let regions = placement.regions.into_iter().map(|region| {
            let count = counts.get(&region).copied().unwrap_or_default();
            (region, count)
        });
        Ok(Catalog {
            version: VERSION,
            at: now,
            regions: regions.filter(|(region, _)| is_region(region)).collect(),
            gpus,
            rest: self.estimates(&sizes).await?,
            deposit: Funding::dollars(funding.default_deposit_usd, "defaultDepositUsd")?,
        })
    }

    /// What the Console thinks these sizes cost in a month.
    async fn estimates(&self, sizes: &[Size]) -> Result<Vec<(Size, u64)>, Refused> {
        let mut all = Vec::new();
        for some in sizes.chunks(SIZES) {
            let specs = some.iter().map(|size| {
                let Spec {
                    cpu,
                    memory,
                    storage,
                } = Spec::from(*size);
                json!({ "cpu": cpu, "memory": memory, "storage": storage })
            });
            let specs = Value::Array(specs.collect());
            let said: Vec<Estimate> = self.ask_openly(paths::PRICING, Some(&specs)).await?;
            // By what each one is about and not by its place, because a price must not move to another size.
            for size in some {
                let spec = Spec::from(*size);
                let found = said.iter().find(|one| one.spec == spec);
                let found = found.ok_or_else(|| {
                    unreadable(paths::PRICING, "a size that was asked for is missing")
                })?;
                // Without a price there is no offer.
                all.extend(dollars(found.akash).map(|month| (*size, month)));
            }
        }
        Ok(all)
    }
}

/// The cards that are free and have a price. The same card can stand there with two interfaces, and then the
/// higher price counts, because the bid can come from either.
fn cards(vendors: &[Vendor], bids: &[Bid]) -> Vec<Card> {
    let mut free: BTreeMap<Gpu, u32> = BTreeMap::new();
    for model in vendors
        .iter()
        .filter(|one| one.vendor == NVIDIA)
        .flat_map(|one| &one.models)
    {
        if !is_model(&model.name) {
            continue;
        }
        for variant in &model.variants {
            let Some(memory_gib) = variant.memory.as_deref().and_then(gib) else {
                continue;
            };
            let gpu = Gpu {
                model: model.name.clone(),
                memory_gib,
            };
            let most = free.entry(gpu).or_default();
            *most = variant.max_node_free_units.max(*most);
        }
    }
    let price = |gpu: &Gpu| {
        let same = bids.iter().filter(|bid| {
            bid.vendor == NVIDIA && bid.model == gpu.model && gib(&bid.ram) == Some(gpu.memory_gib)
        });
        let prices = same.filter_map(|bid| {
            let price = bid.price.as_ref().filter(|price| price.currency == "USD")?;
            dollars(price.max)
        });
        prices.max()
    };
    free.into_iter()
        .filter(|(_, free)| *free > 0)
        .filter_map(|(gpu, free)| {
            let hour = price(&gpu)?;
            Some(Card { gpu, hour, free })
        })
        .collect()
}

/// It goes into the document and into messages.
fn is_region(text: &str) -> bool {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
    !text.is_empty() && text.len() <= 60 && text != ANYWHERE && text.bytes().all(is_plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_without_a_free_unit_or_without_a_price_is_no_offer() {
        let placement: Placement = serde_json::from_value(json!({
            "regions": ["eu-west"],
            "regionProviderCounts": { "eu-west": 2 },
            "gpus": [
                { "vendor": "nvidia", "models": [
                    { "name": "a100", "variants": [
                        { "memory": null, "interface": null, "maxNodeFreeUnits": 8 },
                        { "memory": "80Gi", "interface": "sxm", "maxNodeFreeUnits": 4 },
                        { "memory": "80Gi", "interface": "pcie", "maxNodeFreeUnits": 2 },
                    ] },
                    { "name": "b300", "variants": [{ "memory": "288Gi", "interface": null, "maxNodeFreeUnits": 0 }] },
                    { "name": "t4", "variants": [{ "memory": "16Gi", "interface": null, "maxNodeFreeUnits": 1 }] },
                ] },
                { "vendor": "amd", "models": [
                    { "name": "mi300", "variants": [{ "memory": "128Gi", "interface": null, "maxNodeFreeUnits": 8 }] },
                ] },
            ],
        }))
        .expect("an answer");
        let bids: Bids = serde_json::from_value(json!({ "models": [
            { "vendor": "nvidia", "model": "a100", "ram": "80Gi", "price": { "currency": "USD", "max": 1.5 } },
            { "vendor": "nvidia", "model": "a100", "ram": "80Gi", "price": { "currency": "USD", "max": 1.91 } },
            { "vendor": "nvidia", "model": "t4", "ram": "16Gi", "price": null },
            { "vendor": "nvidia", "model": "b300", "ram": "288Gi", "price": { "currency": "USD", "max": 9.0 } },
        ] }))
        .expect("an answer");
        let found = cards(&placement.gpus, &bids.models);
        let a100 = Gpu {
            model: "a100".to_owned(),
            memory_gib: 80,
        };
        assert_eq!(
            found,
            [Card {
                gpu: a100,
                hour: 1_910_000,
                free: 4
            }]
        );
    }
}
