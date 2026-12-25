//! Regions, quotas and what was paid for before. anyrig looks at a commitment and never makes one, because
//! nobody can give one back.

use std::collections::{BTreeMap, BTreeSet};

use anyrig_provider_contract::{
    Beside, Failure, FailureKind, Market, Notice, PricePoint, Quota, Region, Reservation,
};
use anyrig_types::server::Capacity;
use async_trait::async_trait;
use jiff::Timestamp;
use serde::Deserialize;

use crate::{
    GoogleCloud,
    call::refused::quota_page,
    kept::micros,
    price::skus::Pair,
    server::{Id, image::number, labels::small, region_of},
    zones::{Count, Place, cores_metric, gpu_metric, places, whole_number},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Commitment {
    id: String,
    status: Option<String>,
    plan: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    end_timestamp: Option<Timestamp>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reserved {
    id: String,
    status: Option<String>,
    specific_reservation: Option<Specific>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Specific {
    count: Option<serde_json::Value>,
    in_use_count: Option<serde_json::Value>,
    instance_properties: Option<Properties>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Properties {
    machine_type: Option<String>,
}

/// What a quota counts, in Google's own measure.
fn measure(metric: &str) -> &'static str {
    match metric {
        _ if metric.ends_with("_GB") => "GB",
        _ if metric.contains("CPUS") => "CPUs",
        _ if metric.contains("GPUS") => "GPUs",
        "INSTANCES" => "servers",
        _ if metric.contains("ADDRESSES") => "addresses",
        _ => "pieces",
    }
}

fn capacity(metric: &str) -> Option<Capacity> {
    if metric.starts_with("PREEMPTIBLE_") {
        return Some(Capacity::Spot);
    }
    // Until a project has a quota of its own for Spot, the usual ones count both.
    None
}

fn quota(
    project: &str,
    region: &str,
    count: &Count,
    types: &BTreeMap<String, Vec<String>>,
) -> Option<Quota> {
    let name = count.metric.clone()?;
    Some(Quota {
        region: region.to_owned(),
        capacity: capacity(&name),
        server_types: types.get(&name).cloned().unwrap_or_default(),
        measure: measure(&name).to_owned(),
        most: whole_number(count.limit?)?,
        used: count.usage.and_then(whole_number),
        more: Some(quota_page(project)),
        name,
    })
}

#[async_trait]
impl Market for GoogleCloud {
    async fn regions(&self) -> Result<Vec<Region>, Failure> {
        let project = self.caller.login.project().await?;
        let path = format!("projects/{project}/regions?maxResults=500");
        let found: Vec<Place> = self.caller.list(&path, "compute.regions.list").await?;
        let region = |found: Place| {
            let known = places::of(&found.name);
            Region {
                place: known.map(|known| known.town.to_owned()),
                country: known.map(|known| known.country.to_owned()),
                at: known.map(|known| known.at),
                is_on: found.status.map(|status| status == "UP"),
                name: found.name,
            }
        };
        Ok(found.into_iter().map(region).collect())
    }

    async fn quotas(&self, region: &str) -> Result<Vec<Quota>, Failure> {
        let project = self.caller.login.project().await?;
        let (place, whole, prices) = tokio::try_join!(
            self.caller.place(region),
            self.caller.whole_project(),
            self.prices(region)
        )?;
        // Which types each one counts, so that a person sees what a number stands for.
        let mut types: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (name, kind) in &prices.types {
            let mut counts = |metric: &str| {
                let types = types.entry(metric.to_owned()).or_default();
                types.insert(name.clone());
            };
            counts(cores_metric(kind.family()));
            counts("PREEMPTIBLE_CPUS");
            counts("CPUS_ALL_REGIONS");
            counts("INSTANCES");
            if let Some(gpu) = &kind.gpu {
                counts("GPUS_ALL_REGIONS");
                if let Some(metric) = gpu_metric(&gpu.name) {
                    counts(metric);
                    counts(&format!("PREEMPTIBLE_{metric}"));
                }
            }
        }
        let types = types
            .into_iter()
            .map(|(metric, names)| (metric, names.into_iter().collect()))
            .collect();
        let Some(here) = place.quotas() else {
            let why = format!("Google could not read the quotas of {region} just now");
            return Err(
                Failure::new(FailureKind::NoAnswer, why).with_fix("Ask again in a few minutes")
            );
        };
        let counts = here.iter().chain(&whole.quotas);
        Ok(counts
            .filter_map(|count| quota(project, region, count, &types))
            .collect())
    }

    /// Commitments, also those that have ended, and rooms that are held. Both bill whether they are used or not.
    async fn reservations(&self, region: &str) -> Result<Vec<Reservation>, Failure> {
        let (commitments, held) = tokio::try_join!(
            self.caller
                .everywhere::<Commitment>("commitments", None, "compute.commitments.list"),
            self.caller
                .everywhere::<Reserved>("reservations", None, "compute.reservations.list"),
        )?;
        let mut all = Vec::new();
        for (_, one) in commitments.into_iter().filter(|(place, _)| place == region) {
            let plan = match one.plan.as_deref() {
                Some("TWELVE_MONTH") => "one year".to_owned(),
                Some("THIRTY_SIX_MONTH") => "three years".to_owned(),
                other => small(other),
            };
            all.push(Reservation {
                id: one.id,
                kind: format!(
                    "committed use for {plan}, {}, {}",
                    small(one.kind.as_deref()),
                    small(one.status.as_deref())
                ),
                region: Some(region.to_owned()),
                server_type: None,
                count: None,
                used: None,
                ends: one.end_timestamp,
                price_per_hour: None,
            });
        }
        let held = held
            .into_iter()
            .filter(|(zone, _)| region_of(zone) == region);
        for (zone, one) in held {
            let specific = one.specific_reservation.as_ref();
            let count = |value: Option<&serde_json::Value>| u32::try_from(number(value?)?).ok();
            all.push(Reservation {
                id: one.id,
                kind: format!("reservation in {zone}, {}", small(one.status.as_deref())),
                region: Some(region.to_owned()),
                server_type: specific.and_then(|specific| {
                    specific.instance_properties.as_ref()?.machine_type.clone()
                }),
                count: specific.and_then(|specific| count(specific.count.as_ref())),
                used: specific.and_then(|specific| count(specific.in_use_count.as_ref())),
                ends: None,
                price_per_hour: None,
            });
        }
        Ok(all)
    }

    async fn price_history(
        &self,
        _region: &str,
        _server_type: &str,
        _since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        let why = "Google Cloud tells only what Spot costs now, and not what it did cost before";
        Err(Failure::new(FailureKind::Unsupported, why)
            .with_fix("Look at the price of now: anyrig types"))
    }

    /// Google warns only on the server itself. From here one sees only that it was taken.
    async fn notice(&self, id: &str) -> Result<Notice, Failure> {
        let id = Id::read(id)?;
        let server = self.caller.server(id).await?;
        if server
            .as_ref()
            .is_some_and(|server| server.status == "RUNNING")
        {
            return Ok(Notice::None);
        }
        if !self.caller.is_taken_back(id).await? {
            return Ok(Notice::None);
        }
        Ok(match server {
            Some(_) => Notice::Leaving { at: None },
            None => Notice::Taken,
        })
    }

    async fn beside(&self, region: &str) -> Result<Beside, Failure> {
        let (prices, bucket) = tokio::try_join!(self.prices(region), self.storage_price(region))?;
        let Pair { demand, .. } = prices.address;
        Ok(Beside {
            snapshot_gib_month: prices.snapshot.and_then(micros),
            image_gib_month: prices.image.and_then(micros),
            bucket_gib_month: bucket.and_then(micros),
            disk_gib_month: prices.disk.and_then(micros),
            address_hour: demand.and_then(micros),
            // Google asks another price for each part of the world that the traffic goes to, so there is no one
            // row of steps. Empty is not known here.
            traffic_out: Vec::new(),
        })
    }
}
