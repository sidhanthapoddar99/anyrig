//! What each size has and whether this subscription may use it, as Azure lists them for a region.

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::specs::{Arch, Gpus, Specs};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    call::Caller,
    group::region,
    refused::Refused,
    value::{encode, text},
};

/// One size of machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Size {
    pub(crate) name: String,
    /// The name of the quota that counts it.
    pub(crate) family: Option<String>,
    pub(crate) specs: Specs,
    /// The generations of virtual hardware that it has, such as `V1,V2`.
    pub(crate) generations: Option<String>,
    /// Whether Azure sells it as Spot.
    pub(crate) spot: bool,
    /// Why this subscription cannot start it in this region.
    pub(crate) barred: Option<String>,
}

impl Size {
    /// Ubuntu's image for it. The names are fixed ones of Canonical's.
    pub(crate) fn image(&self) -> Result<Value, Failure> {
        let sku = match self.specs.arch {
            Some(Arch::Arm) => "server-arm64",
            Some(Arch::X86) if self.generations.as_deref() == Some("V1") => "server-gen1",
            Some(Arch::X86) => "server",
            None => {
                let why = format!(
                    "Azure does not say which processor {} has, so no image can be chosen for it",
                    self.name
                );
                return Err(Failure::new(FailureKind::Unsupported, why)
                    .with_fix("Choose another size: anyrig types"));
            }
        };
        Ok(json!({
            "publisher": "Canonical",
            "offer": "ubuntu-26_04-lts",
            "sku": sku,
            "version": "latest",
        }))
    }
}

/// A name of a size goes into filters and into a template.
pub(crate) fn is_size(name: &str) -> bool {
    let is_one = |byte: u8| byte.is_ascii_alphanumeric() || b"_-".contains(&byte);
    !name.is_empty() && name.len() <= 80 && name.bytes().all(is_one)
}

impl Caller {
    /// Every size that Azure has in this region, with those that this subscription may not use.
    pub(crate) async fn sizes(&self, place: &str) -> Result<Vec<Size>, Refused> {
        let place = region(place)?;
        let path = format!(
            "{}/providers/Microsoft.Compute/skus?api-version=2021-07-01&$filter={}",
            self.subscription(),
            encode(&format!("location eq '{place}'"))
        );
        let all = self.all(&path, "list the sizes of its servers").await?;
        Ok(read(&all))
    }
}

fn read(all: &[Value]) -> Vec<Size> {
    let machines: Vec<_> = all
        .iter()
        .filter(|sku| text(sku, "resourceType") == Some("virtualMachines"))
        .collect();
    // Azure names the number of GPUs only where there are some. Once one size has that word, it is certain
    // that the word is right, and that a size without it has none.
    let names_gpus = machines.iter().any(|sku| able(sku, "GPUs").is_some());
    machines
        .into_iter()
        .filter_map(|sku| size(sku, names_gpus))
        .collect()
}

fn able<'v>(sku: &'v Value, name: &str) -> Option<&'v str> {
    let all = sku.get("capabilities")?.as_array()?;
    let one = all.iter().find(|one| text(one, "name") == Some(name))?;
    text(one, "value")
}

fn size(sku: &Value, names_gpus: bool) -> Option<Size> {
    let name = text(sku, "name").filter(|name| is_size(name))?;
    let gpus = match able(sku, "GPUs") {
        Some(count) => count.parse().ok().map(|count| Gpus {
            count,
            // Azure does not say which model it is.
            model: None,
            memory_mib: None,
        }),
        None => names_gpus.then_some(Gpus::NONE),
    };
    let memory = able(sku, "MemoryGB").and_then(|text| text.parse::<f64>().ok());
    let memory = memory.map(|gib| (gib * 1024.0).round());
    Some(Size {
        name: name.to_owned(),
        family: text(sku, "family").map(str::to_owned),
        specs: Specs {
            cpus: able(sku, "vCPUs")
                .and_then(|text| text.parse().ok())
                .filter(|cpus| *cpus > 0),
            memory_mib: memory
                .filter(|mib| (1.0..1e12).contains(mib))
                .map(|mib| mib as u64),
            gpus,
            arch: able(sku, "CpuArchitectureType").and_then(|arch| match arch {
                "x64" => Some(Arch::X86),
                "Arm64" => Some(Arch::Arm),
                _ => None,
            }),
        },
        generations: able(sku, "HyperVGenerations").map(str::to_owned),
        spot: able(sku, "LowPriorityCapable") == Some("True"),
        barred: barred(sku),
    })
}

/// A restriction of single zones does not matter, because anyrig names no zone.
fn barred(sku: &Value) -> Option<String> {
    let all = sku.get("restrictions")?.as_array()?;
    let whole = all
        .iter()
        .find(|one| text(one, "type") == Some("Location"))?;
    Some(match text(whole, "reasonCode") {
        Some("NotAvailableForSubscription") => "this subscription may not use it here".to_owned(),
        Some("QuotaId") => {
            "this kind of subscription, such as a free one, may not use it here".to_owned()
        }
        other => format!(
            "Azure bars it here: {}",
            other.unwrap_or("it says no reason")
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sku(name: &str, able: &[(&str, &str)], restrictions: Value) -> Value {
        let able: Vec<_> = able
            .iter()
            .map(|(name, value)| json!({ "name": name, "value": value }))
            .collect();
        json!({
            "resourceType": "virtualMachines",
            "name": name,
            "family": "standardDSv5Family",
            "capabilities": able,
            "restrictions": restrictions,
        })
    }

    #[test]
    fn what_azure_leaves_out_is_not_known() {
        let sizes = read(&[sku("Standard_A", &[], json!([]))]);
        assert_eq!(sizes[0].specs, Specs::default());
        assert!(sizes[0].image().is_err());
        let gpu = sku("Standard_B", &[("GPUs", "1")], json!([]));
        let sizes = read(&[
            sku(
                "Standard_A",
                &[("vCPUs", "2"), ("MemoryGB", "3.5")],
                json!([]),
            ),
            gpu,
        ]);
        assert_eq!(sizes[0].specs.gpus, Some(Gpus::NONE));
        assert_eq!(sizes[0].specs.memory_mib, Some(3584));
    }

    #[test]
    fn a_zone_bars_nothing_and_a_region_does() {
        let zone = json!([{ "type": "Zone", "reasonCode": "NotAvailableForSubscription" }]);
        let whole = json!([{ "type": "Location", "reasonCode": "NotAvailableForSubscription" }]);
        let sizes = read(&[sku("Standard_A", &[], zone), sku("Standard_B", &[], whole)]);
        assert_eq!(sizes[0].barred, None);
        assert!(sizes[1].barred.is_some());
    }
}
