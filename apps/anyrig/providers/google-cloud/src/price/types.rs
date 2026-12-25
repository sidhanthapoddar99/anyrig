//! The types that anyrig starts, and what the name of one says.
//!
//! Google sells a GPU in two ways. Some types hold theirs. An N1 takes one beside it, and anyrig then puts it
//! into the type's name, because everything above knows one text for a type and the price must follow from it.

use std::collections::BTreeMap;

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::specs::{Arch, Gpus, Specs};
use serde::{Deserialize, Serialize};

use crate::{
    call::{Caller, refused::Refused},
    price::families::{GPUS, known},
};

/// The one GPU that is offered beside a type, the types that take it, and how many at once.
const BESIDE: &str = "nvidia-tesla-t4";
const TAKES_ONE: [&str; 3] = ["n1-standard-4", "n1-standard-8", "n1-standard-16"];
const COUNTS: [u32; 3] = [1, 2, 4];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Gpu {
    /// Google's own name, such as `nvidia-l4`.
    pub(crate) name: String,
    pub(crate) count: u32,
    /// The start has to ask for it, because the type does not hold it.
    pub(crate) is_beside: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Type {
    /// As anyrig names it: Google's own name, and the GPU beside it.
    pub(crate) name: String,
    pub(crate) cpus: u32,
    pub(crate) memory_mib: u64,
    pub(crate) gpu: Option<Gpu>,
    /// The zones that have it, by their names.
    pub(crate) zones: Vec<String>,
}

impl Type {
    /// The name of the machine type at Google.
    pub(crate) fn base(&self) -> &str {
        self.name
            .split_once('+')
            .map_or(&self.name, |(base, _)| base)
    }

    pub(crate) fn family(&self) -> &str {
        family_of(&self.name)
    }

    pub(crate) fn arch(&self) -> Option<Arch> {
        known(self.family()).map(|family| family.arch)
    }

    /// The cores that are paid for, in quarters. The small E2 share a core, and Google bills a part of it.
    pub(crate) fn quarters(&self) -> u64 {
        match self.base() {
            "e2-micro" => 1,
            "e2-small" => 2,
            "e2-medium" => 4,
            _ => u64::from(self.cpus) * 4,
        }
    }

    pub(crate) fn specs(&self) -> Specs {
        let gpus = self.gpu.as_ref().map_or(Gpus::NONE, |gpu| {
            let model = GPUS.iter().find(|model| model.name == gpu.name);
            Gpus {
                count: gpu.count,
                model: model.map(|model| model.model.to_owned()),
                memory_mib: model.map(|model| model.memory_gib * 1024),
            }
        });
        Specs {
            cpus: Some(self.cpus),
            memory_mib: Some(self.memory_mib),
            gpus: Some(gpus),
            arch: self.arch(),
        }
    }
}

pub(crate) fn family_of(name: &str) -> &str {
    name.split_once('-').map_or(name, |(family, _)| family)
}

/// Whether the sum of cores, memory and GPUs is the whole price of such a type. One with disks inside, on bare
/// metal or in a shape of its own has more parts.
fn is_a_plain_sum(name: &str) -> bool {
    let parts: Vec<&str> = name.split('-').collect();
    let is_known = |family: &str| known(family).is_some();
    match parts.as_slice() {
        ["e2", "micro" | "small" | "medium"] => true,
        ["a2", "highgpu" | "megagpu", _] => true,
        [family, "standard" | "highmem" | "highcpu", _] => is_known(family) && *family != "a2",
        _ => false,
    }
}

/// Refuses every name whose shape anyrig does not write itself, before Google is asked.
pub(crate) fn checked(name: &str) -> Result<(), Failure> {
    let (base, gpu) = match name.split_once('+') {
        Some((base, gpu)) => (base, Some(gpu)),
        None => (name, None),
    };
    let takes = |gpu: &str| {
        let is_one = |count: &u32| gpu == format!("{count}x{BESIDE}");
        TAKES_ONE.contains(&base) && COUNTS.iter().any(is_one)
    };
    if is_a_plain_sum(base) && gpu.is_none_or(takes) {
        return Ok(());
    }
    let why = format!(
        "anyrig cannot start the type {name:?} at Google Cloud, or does not know its price"
    );
    Err(Failure::new(FailureKind::WrongRegion, why).with_fix("See which there are: anyrig types"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    name: String,
    guest_cpus: u32,
    memory_mb: u64,
    architecture: Option<String>,
    deprecated: Option<serde_json::Value>,
    #[serde(default)]
    accelerators: Vec<Held>,
    bundled_local_ssds: Option<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Held {
    guest_accelerator_type: String,
    guest_accelerator_count: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accelerator {
    name: String,
    maximum_cards_per_instance: Option<u32>,
    deprecated: Option<serde_json::Value>,
}

impl Caller {
    /// Every type that these zones have. Each zone is asked by itself, because a region has only a few, and the
    /// list over all zones of the world has many times as many pages.
    pub(crate) async fn types(
        &self,
        zones: &[&str],
        with_gpus: bool,
    ) -> Result<BTreeMap<String, Type>, Refused> {
        let project = self.login.project().await?;
        let mut types: BTreeMap<String, Type> = BTreeMap::new();
        for zone in zones {
            let machines = format!("projects/{project}/zones/{zone}/machineTypes?maxResults=500");
            let gpus = format!("projects/{project}/zones/{zone}/acceleratorTypes?maxResults=500");
            let (machines, gpus) = tokio::try_join!(
                self.list::<Listed>(&machines, "compute.machineTypes.list"),
                self.list::<Accelerator>(&gpus, "compute.acceleratorTypes.list"),
            )?;
            let beside = gpus
                .iter()
                .find(|gpu| gpu.name == BESIDE && gpu.deprecated.is_none());
            let most = beside.and_then(|gpu| gpu.maximum_cards_per_instance);
            for listed in &machines {
                for kind in listed.kinds(most.unwrap_or(0), with_gpus) {
                    let known = types.entry(kind.name.clone()).or_insert(kind);
                    known.zones.push((*zone).to_owned());
                }
            }
        }
        Ok(types)
    }
}

impl Listed {
    /// The type itself, and one more for each number of GPUs that it takes beside it.
    fn kinds(&self, most: u32, with_gpus: bool) -> Vec<Type> {
        let has_disks = self.bundled_local_ssds.is_some();
        if self.deprecated.is_some() || has_disks || !is_a_plain_sum(&self.name) {
            return Vec::new();
        }
        let family = family_of(&self.name);
        // Google's word for the processor goes before the table. When both differ, no image would fit for sure.
        let arch = self.architecture.as_deref().and_then(Arch::named);
        if arch.is_some_and(|arch| known(family).is_none_or(|known| known.arch != arch)) {
            return Vec::new();
        }
        let gpu = match self.accelerators.as_slice() {
            [] => None,
            [one] if with_gpus => Some(Gpu {
                name: one.guest_accelerator_type.clone(),
                count: one.guest_accelerator_count,
                is_beside: false,
            }),
            _ => return Vec::new(),
        };
        // A type of these families without a GPU in the answer would be offered too cheap.
        if gpu.is_none() && matches!(family, "g2" | "a2") {
            return Vec::new();
        }
        let plain = Type {
            name: self.name.clone(),
            cpus: self.guest_cpus,
            memory_mib: self.memory_mb,
            gpu,
            zones: Vec::new(),
        };
        let mut kinds = Vec::new();
        if with_gpus && TAKES_ONE.contains(&self.name.as_str()) {
            let counts = COUNTS.iter().filter(|count| **count <= most);
            kinds.extend(counts.map(|count| Type {
                name: format!("{}+{count}x{BESIDE}", self.name),
                gpu: Some(Gpu {
                    name: BESIDE.to_owned(),
                    count: *count,
                    is_beside: true,
                }),
                ..plain.clone()
            }));
        }
        kinds.push(plain);
        kinds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_type_whose_price_is_a_sum_is_taken() {
        for good in [
            "e2-small",
            "e2-standard-2",
            "n1-standard-4+1xnvidia-tesla-t4",
            "g2-standard-4",
            "a2-highgpu-1g",
        ] {
            assert!(checked(good).is_ok(), "{good}");
        }
        for bad in [
            "c4-standard-4",
            "c3-standard-4-lssd",
            "a2-ultragpu-1g",
            "e2-custom-2-4096",
            "n1-standard-4+3xnvidia-tesla-t4",
            "n1-standard-2+1xnvidia-tesla-t4",
            "e2-small+1xnvidia-tesla-t4",
            "../../x",
            "",
        ] {
            assert!(checked(bad).is_err(), "{bad}");
        }
    }
}
