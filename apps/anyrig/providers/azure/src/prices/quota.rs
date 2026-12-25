//! How many cores this subscription may have at once, and how many are taken.
//!
//! Azure counts the cores of a server on demand twice: for the whole region and for the family of its size.
//! Spot has one count of its own. All of it is asked before each start and never kept, because another program
//! can use it up.

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::server::Capacity;

use crate::{
    call::Caller,
    group::{COMPUTE_API, region},
    price::Prices,
    refused::Refused,
    size::Size,
    value::{at, text},
};

pub(crate) const ALL_CORES: &str = "cores";
pub(crate) const SPOT_CORES: &str = "lowPriorityCores";
/// anyrig asks for no quota itself, because that is a form with a person's name on it.
pub(crate) const MORE: &str = "Ask for more in the Azure portal, on the page Quotas";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Usage {
    /// Azure's own word, such as `standardDSv5Family`.
    pub(crate) name: String,
    /// The same for a person.
    pub(crate) title: String,
    pub(crate) used: u64,
    pub(crate) most: u64,
}

impl Usage {
    fn has_room(&self, cores: u32) -> bool {
        self.used
            .checked_add(cores.into())
            .is_some_and(|all| all <= self.most)
    }
}

impl Caller {
    pub(crate) async fn usages(&self, place: &str) -> Result<Vec<Usage>, Refused> {
        let path = format!(
            "{}/providers/Microsoft.Compute/locations/{}/usages?{COMPUTE_API}",
            self.subscription(),
            region(place)?
        );
        let all = self.all(&path, "list the quotas").await?;
        let one = |line: &serde_json::Value| {
            let name = text(line, "name/value")?;
            // A limit below zero stands for none.
            let most = at(line, "limit")?;
            let most = most.as_u64().or_else(|| most.as_i64().map(|_| u64::MAX))?;
            Some(Usage {
                name: name.to_owned(),
                title: text(line, "name/localizedValue").unwrap_or(name).to_owned(),
                used: at(line, "currentValue")?.as_u64()?,
                most,
            })
        };
        Ok(all.iter().filter_map(one).collect())
    }
}

/// The quotas that count a server of this size.
fn counted<'u>(usages: &'u [Usage], size: &Size, capacity: Capacity) -> Vec<&'u Usage> {
    let names = match capacity {
        Capacity::Spot => vec![SPOT_CORES],
        Capacity::OnDemand => std::iter::once(ALL_CORES)
            .chain(size.family.as_deref())
            .collect(),
    };
    let is_one = |usage: &&Usage| {
        names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&usage.name))
    };
    usages.iter().filter(is_one).collect()
}

/// Refuses when a quota has no room for this size. A quota that Azure does not list says nothing, and then the
/// start itself shows it.
pub(crate) fn has_room(
    usages: &[Usage],
    size: &Size,
    capacity: Capacity,
    place: &str,
) -> Result<(), Failure> {
    let Some(cores) = size.specs.cpus else {
        return Ok(());
    };
    let full: Vec<_> = counted(usages, size, capacity)
        .into_iter()
        .filter(|usage| !usage.has_room(cores))
        .map(|usage| {
            format!(
                "{} in {place} has {} of {} in use",
                usage.title, usage.used, usage.most
            )
        })
        .collect();
    if full.is_empty() {
        return Ok(());
    }
    let why = format!(
        "{} needs {cores} cores, and the quota has no room: {}",
        size.name,
        full.join(", and ")
    );
    Err(Failure::new(FailureKind::QuotaFull, why).with_fix(MORE))
}

/// The cheapest size with at least the same that this subscription can start right now. It is only named and
/// never started.
pub(crate) fn another(
    prices: &Prices,
    usages: &[Usage],
    like: &Size,
    capacity: Capacity,
) -> Option<String> {
    let has = |size: &Size| {
        size.name != like.name
            && size.barred.is_none()
            && size.specs.arch == like.specs.arch
            && size.specs.cpus.is_some()
            && size.specs.cpus >= like.specs.cpus
            && size.specs.memory_mib >= like.specs.memory_mib
            && has_room(usages, size, capacity, "").is_ok()
    };
    let found = prices
        .priced(capacity)
        .filter(|(size, _)| has(size))
        .min_by_key(|(_, hour)| *hour);
    found.map(|(size, _)| size.name.clone())
}

#[cfg(test)]
mod tests {
    use anyrig_types::specs::Specs;

    use super::*;

    fn usage(name: &str, used: u64, most: u64) -> Usage {
        Usage {
            name: name.to_owned(),
            title: format!("the quota {name}"),
            used,
            most,
        }
    }

    #[test]
    fn both_quotas_need_room_and_spot_has_its_own() {
        let size = Size {
            name: "Standard_D2s_v5".to_owned(),
            family: Some("standardDSv5Family".to_owned()),
            specs: Specs {
                cpus: Some(2),
                ..Specs::default()
            },
            generations: None,
            spot: true,
            barred: None,
        };
        let check = |cores, family, spot, capacity| {
            let usages = [
                usage(ALL_CORES, cores, 10),
                usage("StandardDSv5Family", family, 10),
                usage(SPOT_CORES, spot, 10),
            ];
            has_room(&usages, &size, capacity, "eastus")
        };
        assert!(check(8, 8, 10, Capacity::OnDemand).is_ok());
        let full = check(0, 9, 0, Capacity::OnDemand).expect_err("full");
        assert_eq!(full.kind, FailureKind::QuotaFull);
        assert!(
            full.message.contains("StandardDSv5Family"),
            "{}",
            full.message
        );
        assert!(check(9, 0, 0, Capacity::OnDemand).is_err());
        assert!(check(10, 10, 8, Capacity::Spot).is_ok());
        assert!(check(0, 0, 9, Capacity::Spot).is_err());
    }
}
