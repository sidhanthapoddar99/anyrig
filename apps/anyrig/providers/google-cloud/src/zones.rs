//! Regions, their zones and their quotas. anyrig speaks of regions, and Google starts a server in a zone.

pub(crate) mod market;
pub(crate) mod network;
pub(crate) mod places;

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::server::Capacity;
use serde::Deserialize;
use serde_json::Value;

use crate::{
    call::{
        Caller,
        refused::{Refused, quota_page},
        words::{is_name, last},
    },
    price::types::Type,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Place {
    pub(crate) name: String,
    pub(crate) status: Option<String>,
    #[serde(default)]
    zones: Vec<String>,
    #[serde(default)]
    quotas: Vec<Count>,
    quota_status_warning: Option<Value>,
}

#[derive(Default, Deserialize)]
pub(crate) struct Whole {
    #[serde(default)]
    pub(crate) quotas: Vec<Count>,
}

/// How many the project may have of something. Google writes both numbers with a decimal point.
#[derive(Clone, Deserialize)]
pub(crate) struct Count {
    pub(crate) metric: Option<String>,
    pub(crate) limit: Option<f64>,
    pub(crate) usage: Option<f64>,
}

impl Place {
    /// The zones in the order of their names.
    pub(crate) fn zones(&self) -> Vec<&str> {
        let mut zones: Vec<_> = self.zones.iter().map(|zone| last(zone)).collect();
        zones.sort_unstable();
        zones.dedup();
        zones
    }

    /// `None` when Google says that it could not read them. What stands there then is no quota, also when it is 0.
    pub(crate) fn quotas(&self) -> Option<&[Count]> {
        self.quota_status_warning.is_none().then_some(&self.quotas)
    }
}

/// Whether something at this place shows in the list of this region. A place that is wider than a region, such as
/// `us`, `eur4` or `global`, has no line in its name. What lies there shows in every region of that part of the
/// world with the same ID, and in every region at all when nobody knows the part, because hidden in all of them
/// it would bill with nobody knowing.
pub(crate) fn shows_in(place: &str, region: &str) -> bool {
    if place == region || place.contains('-') {
        return place == region;
    }
    // How the names of the wider places begin, and how those of the regions in them do.
    let parts = [
        ("us", "us"),
        ("nam", "us"),
        ("eu", "europe"),
        ("asia", "asia"),
    ];
    let part = parts.iter().find(|(wide, _)| place.starts_with(wide));
    part.is_none_or(|(_, part)| region.split('-').next() == Some(*part))
}

impl Caller {
    pub(crate) async fn place(&self, region: &str) -> Result<Place, Refused> {
        let unknown = || {
            let why = format!("Google Cloud has no region {region:?} for this project");
            Failure::new(FailureKind::WrongRegion, why)
                .with_fix("See which there are: gcloud compute regions list")
        };
        if !is_name(region) {
            return Err(unknown().into());
        }
        let project = self.login.project().await?;
        let path = format!("projects/{project}/regions/{region}");
        let place: Option<Place> = self.read_one(&path, "compute.regions.get").await?;
        let place = place.ok_or_else(unknown)?;
        if place.name != region || place.status.as_deref() != Some("UP") {
            let why = format!("Google says that the region {region} does not work right now");
            return Err(Failure::new(FailureKind::NoCapacity, why).into());
        }
        Ok(place)
    }

    /// The quotas that count over all regions.
    pub(crate) async fn whole_project(&self) -> Result<Whole, Refused> {
        let project = self.login.project().await?;
        self.read(&format!("projects/{project}"), "compute.projects.get")
            .await
    }
}

/// Whether one more server of this type fits, with a disk of this size. Every quota that is too small has a
/// line of its own. A quota that Google does not name or could not read stops nothing, because Google itself
/// still says no.
pub(crate) fn room(
    project: &str,
    place: &Place,
    whole: &Whole,
    (kind, capacity): (&Type, Capacity),
    disk_gib: u64,
) -> Vec<Failure> {
    let here = place.quotas().unwrap_or_default();
    let mut asked: Vec<(&[Count], String, u64)> = vec![
        (
            &whole.quotas,
            "CPUS_ALL_REGIONS".to_owned(),
            u64::from(kind.cpus),
        ),
        (here, "INSTANCES".to_owned(), 1),
        (here, "IN_USE_ADDRESSES".to_owned(), 1),
        (here, "SSD_TOTAL_GB".to_owned(), disk_gib),
    ];
    // A project that has a quota of its own for Spot uses only that one.
    let spot = capacity == Capacity::Spot;
    let has = |metric: &str| {
        let mut found = here.iter().filter(|q| q.metric.as_deref() == Some(metric));
        found.any(|quota| quota.limit.is_some_and(|limit| limit > 0.0))
    };
    let cores = if spot && has("PREEMPTIBLE_CPUS") {
        "PREEMPTIBLE_CPUS"
    } else {
        cores_metric(kind.family())
    };
    asked.push((here, cores.to_owned(), u64::from(kind.cpus)));
    if let Some(gpu) = &kind.gpu {
        let count = u64::from(gpu.count);
        asked.push((&whole.quotas, "GPUS_ALL_REGIONS".to_owned(), count));
        if let Some(metric) = gpu_metric(&gpu.name) {
            let of_spot = format!("PREEMPTIBLE_{metric}");
            let metric = if spot && has(&of_spot) {
                of_spot
            } else {
                metric.to_owned()
            };
            asked.push((here, metric, count));
        }
    }
    let asked = asked.into_iter();
    asked
        .filter_map(|(counts, metric, more)| too_small(project, &place.name, counts, &metric, more))
        .collect()
}

fn too_small(
    project: &str,
    region: &str,
    counts: &[Count],
    metric: &str,
    more: u64,
) -> Option<Failure> {
    let count = counts
        .iter()
        .find(|q| q.metric.as_deref() == Some(metric))?;
    let (limit, usage) = (whole_number(count.limit?)?, whole_number(count.usage?)?);
    if usage.checked_add(more)? <= limit {
        return None;
    }
    let why = format!(
        "The quota {metric} of the project {project} is too small in {region}: it allows {limit}, {usage} are \
         in use, and this server needs {more}"
    );
    Some(Failure::new(FailureKind::QuotaFull, why).with_fix(quota_page(project)))
}

/// `None` for a number that no quota can be. A limit of the largest size means that there is none.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the range is checked in the line before"
)]
pub(crate) fn whole_number(number: f64) -> Option<u64> {
    let fits = number.is_finite() && (0.0..=9.0e15).contains(&number);
    fits.then(|| number.ceil() as u64)
}

/// The quota that counts the cores of a family. A family without a line of its own counts in the common one.
pub(crate) fn cores_metric(family: &str) -> &'static str {
    match family {
        "n2" => "N2_CPUS",
        "n2d" => "N2D_CPUS",
        "c2" => "C2_CPUS",
        "c2d" => "C2D_CPUS",
        "c3" => "C3_CPUS",
        "a2" => "A2_CPUS",
        "t2d" => "T2D_CPUS",
        _ => "CPUS",
    }
}

pub(crate) fn gpu_metric(gpu: &str) -> Option<&'static str> {
    match gpu {
        "nvidia-tesla-t4" => Some("NVIDIA_T4_GPUS"),
        "nvidia-l4" => Some("NVIDIA_L4_GPUS"),
        "nvidia-tesla-a100" => Some("NVIDIA_A100_GPUS"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lies_in_no_one_region_shows_somewhere() {
        for (place, region, shows) in [
            ("us-east1", "us-east1", true),
            ("us-east1", "us-east4", false),
            ("us", "us-east4", true),
            ("nam4", "us-central1", true),
            ("eur4", "europe-west4", true),
            ("eu", "us-east1", false),
            ("asia1", "asia-northeast1", true),
            ("global", "europe-west3", true),
            ("", "europe-west3", true),
        ] {
            assert_eq!(shows_in(place, region), shows, "{place} in {region}");
        }
    }

    #[test]
    fn quotas_that_google_could_not_read_are_not_known() {
        let read = |warning: Value| -> Place {
            serde_json::from_value(serde_json::json!({
                "name": "us-east1",
                "quotas": [{"metric": "INSTANCES", "limit": 0.0, "usage": 0.0}],
                "quotaStatusWarning": warning,
            }))
            .expect("a region")
        };
        assert_eq!(read(Value::Null).quotas().map(<[Count]>::len), Some(1));
        let warning = serde_json::json!({"code": "UNREACHABLE"});
        assert!(read(warning).quotas().is_none());
    }
}
