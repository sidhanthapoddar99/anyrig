//! Regions, quotas and what was paid for before. anyrig looks at a commitment and never makes one, because
//! nobody can give one back.

use std::collections::{BTreeMap, BTreeSet};

use anyrig_provider_contract::{
    Beside, Failure, FailureKind, Gets, Market, Notice, PricePoint, Quota, Region, Reservation,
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
    /// Only a server that names it gets a place in it.
    #[serde(default)]
    specific_reservation_required: bool,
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

/// How the names of the quotas begin that count only Spot.
const OF_SPOT: &str = "PREEMPTIBLE_";
/// The one for the cores of every family.
const SPOT_CORES: &str = "PREEMPTIBLE_CPUS";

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

/// Which servers a quota counts. Until a project has one of its own for Spot, which is one above 0, the usual one
/// counts both, and Google shows the other one with 0. That 0 is no limit, so it gives `None`.
fn capacity(metric: &str, all: &[Count]) -> Option<Option<Capacity>> {
    let has = |metric: &str| {
        let its = all.iter().find(|q| q.metric.as_deref() == Some(metric));
        its.is_some_and(|its| its.limit.is_some_and(|limit| limit > 0.0))
    };
    if metric.starts_with(OF_SPOT) {
        return has(metric).then_some(Some(Capacity::Spot));
    }
    let of_spot = if metric.ends_with("CPUS") {
        SPOT_CORES.to_owned()
    } else {
        format!("{OF_SPOT}{metric}")
    };
    Some(has(&of_spot).then_some(Capacity::OnDemand))
}

/// `all` are the quotas beside this one.
fn quota(
    project: &str,
    region: &str,
    (count, all): (&Count, &[Count]),
    types: &BTreeMap<String, Vec<String>>,
) -> Option<Quota> {
    let name = count.metric.clone()?;
    Some(Quota {
        region: region.to_owned(),
        capacity: capacity(&name, all)?,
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
            counts(SPOT_CORES);
            counts("CPUS_ALL_REGIONS");
            counts("INSTANCES");
            if let Some(gpu) = &kind.gpu {
                counts("GPUS_ALL_REGIONS");
                if let Some(metric) = gpu_metric(&gpu.name) {
                    counts(metric);
                    counts(&format!("{OF_SPOT}{metric}"));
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
        // Those of the whole project count both kinds, whatever stands beside them.
        let here = here.iter().map(|count| (count, here));
        let counts = here.chain(whole.quotas.iter().map(|count| (count, &[][..])));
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
                holds_machines: false,
                gets: if one.status.as_deref() == Some("ACTIVE") {
                    Gets::Perhaps
                } else {
                    Gets::Never
                },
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
                holds_machines: true,
                // A start tries one zone after the other, and the place is only in its own.
                gets: if one.specific_reservation_required || one.status.as_deref() != Some("READY")
                {
                    Gets::Never
                } else {
                    Gets::Perhaps
                },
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Google shows the quota for Spot with 0 until a project has one, and that 0 stops nothing.
    #[test]
    fn a_quota_for_spot_of_nothing_is_no_limit() {
        let count = |metric: &str, limit: f64| Count {
            metric: Some(metric.to_owned()),
            limit: Some(limit),
            usage: Some(1.0),
        };
        for (spot, both, own) in [
            (0.0, None, None),
            (24.0, Some(Capacity::OnDemand), Some(Some(Capacity::Spot))),
        ] {
            let all = [count("CPUS", 8.0), count(SPOT_CORES, spot)];
            assert_eq!(capacity("CPUS", &all), Some(both));
            assert_eq!(capacity(SPOT_CORES, &all), own);
            let shown = quota("p-1", "r", (&all[1], &all), &BTreeMap::new());
            assert_eq!(shown.map(|its| its.most), own.map(|_| 24));
        }
    }
}
