//! Where servers can be started, how many, what is reserved already and what is paid beside a server. It buys
//! nothing: every request here is a question.

use anyrig_provider_contract::{
    Beside, Failure, FailureKind, Market, Notice, PricePoint, Quota, Region, Reservation, WhyGone,
};
use anyrig_types::server::Capacity;
use async_trait::async_trait;
use jiff::Timestamp;
use serde_json::Value;

use crate::{
    Azure,
    group::Id,
    quota::{ALL_CORES, MORE, SPOT_CORES, Usage},
    refused::unreadable,
    size::Size,
    value::text,
};

/// A number such as `37.3719`, in thousandths.
fn thousandths(text: &str) -> Option<i32> {
    let number = text.trim().parse::<f64>().ok()?;
    ((-360.0..=360.0).contains(&number)).then(|| (number * 1000.0).round() as i32)
}

/// Only a real region is one. Azure lists logical ones too, such as `europe`.
fn region_of(value: &Value) -> Option<Region> {
    let of = |path: &str| text(value, path);
    if of("metadata/regionType") != Some("Physical") {
        return None;
    }
    let place = of("metadata/physicalLocation").or(of("displayName"));
    let north = of("metadata/latitude").and_then(thousandths);
    let east = of("metadata/longitude").and_then(thousandths);
    Some(Region {
        name: of("name")?.to_owned(),
        place: place.map(str::to_owned),
        // Azure names a region of the world and no country.
        country: None,
        at: north.zip(east),
        is_on: None,
    })
}

fn quota_of(usage: &Usage, sizes: &[Size], place: &str) -> Option<Quota> {
    let is = |name: &str| usage.name.eq_ignore_ascii_case(name);
    let counts: Vec<_> = sizes
        .iter()
        .filter(|size| match () {
            () if is(ALL_CORES) => true,
            () if is(SPOT_CORES) => size.spot,
            () => size.family.as_deref().is_some_and(is),
        })
        .map(|size| size.name.clone())
        .collect();
    // The rest counts disks, sets and whatever else is not started here. One without a limit is no quota.
    if counts.is_empty() || usage.most == u64::MAX {
        return None;
    }
    Some(Quota {
        name: usage.title.clone(),
        region: place.to_owned(),
        capacity: Some(if is(SPOT_CORES) {
            Capacity::Spot
        } else {
            Capacity::OnDemand
        }),
        server_types: counts,
        measure: "CPU cores".to_owned(),
        most: usage.most,
        used: Some(usage.used),
        more: Some(MORE.to_owned()),
    })
}

#[async_trait]
impl Market for Azure {
    async fn regions(&self) -> Result<Vec<Region>, Failure> {
        let what = "list its regions";
        let path = format!(
            "{}/locations?api-version=2021-04-01",
            self.caller.subscription()
        );
        let all = self.caller.all(&path, what).await?;
        let regions: Vec<_> = all.iter().filter_map(region_of).collect();
        if regions.is_empty() {
            return Err(unreadable(what, "no region is in it").into());
        }
        Ok(regions)
    }

    async fn quotas(&self, region: &str) -> Result<Vec<Quota>, Failure> {
        let (usages, sizes) =
            tokio::try_join!(self.caller.usages(region), self.caller.sizes(region))?;
        let quotas = usages
            .iter()
            .filter_map(|usage| quota_of(usage, &sizes, region));
        Ok(quotas.collect())
    }

    async fn reservations(&self, region: &str) -> Result<Vec<Reservation>, Failure> {
        self.caller.reserved(region).await
    }

    async fn price_history(
        &self,
        region: &str,
        server_type: &str,
        since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        self.caller.spot_prices(region, server_type, since).await
    }

    /// Azure tells an eviction only to the machine itself, half a minute before. From here only a machine that
    /// was taken already can be seen, and one that still runs is not known to stay.
    async fn notice(&self, id: &str) -> Result<Notice, Failure> {
        let id = Id::read(id)?;
        let server = self.caller.exactly(&id).await?;
        if server.is_none() && self.caller.why_gone(&id).await? == WhyGone::TakenBack {
            return Ok(Notice::Taken);
        }
        Err(Failure::new(
            FailureKind::Unsupported,
            "Azure says only to the server itself that it is about to take it back",
        )
        .with_fix("Look from inside the server"))
    }

    async fn beside(&self, region: &str) -> Result<Beside, Failure> {
        self.caller.beside(region).await
    }
}

/// How often the server asks. Azure gives 30 seconds of notice.
pub(crate) const EVERY: std::time::Duration = std::time::Duration::from_secs(10);

/// Asks Azure from inside the server whether it is about to be taken back. The address belongs to every machine
/// at Azure and leaves the host never. The first question can take minutes, and until then it cannot tell.
pub(crate) const CHECK: &str = r#"said=$(curl --noproxy '*' -fsS -m 5 -H Metadata:true 'http://169.254.169.254/metadata/scheduledevents?api-version=2020-07-01') || exit 2
case $said in *'"Events"'*) ;; *) exit 2 ;; esac
one=$(printf %s "$said" | tr -d '\n' | tr '{' '\n' | grep -E '"EventType": *"Preempt"' | head -n 1)
[ -n "$one" ] || exit 1
at=$(printf %s "$one" | sed -n 's/.*"NotBefore": *"\([^"]*\)".*/\1/p')
date -u -d "${at:-now}" +%Y-%m-%dT%H:%M:%SZ || exit 2
"#;

#[cfg(test)]
mod tests {
    use anyrig_types::specs::Specs;

    use super::*;

    /// Azure writes a name now with a big letter and now with a small one, and the biggest number for "no limit".
    #[test]
    fn a_quota_names_the_sizes_that_it_counts() {
        let size = |name: &str, family: &str, spot| Size {
            name: name.to_owned(),
            family: Some(family.to_owned()),
            specs: Specs::default(),
            generations: None,
            spot,
            barred: None,
        };
        let sizes = [
            size("a", "standardDSv5Family", true),
            size("b", "other", false),
        ];
        let of = |name: &str, most| {
            let usage = Usage {
                name: name.to_owned(),
                title: "its title".to_owned(),
                used: 4,
                most,
            };
            let its = quota_of(&usage, &sizes, "eastus")?;
            Some((its.server_types.join(" "), its.capacity, its.most, its.used))
        };
        let (demand, spot) = (Some(Capacity::OnDemand), Some(Capacity::Spot));
        let is = |types: &str, how| Some((types.to_owned(), how, 10, Some(4)));
        assert_eq!(of("StandardDSv5Family", 10), is("a", demand));
        assert_eq!(of(ALL_CORES, 10), is("a b", demand));
        assert_eq!(of(SPOT_CORES, 10), is("a", spot));
        assert_eq!(of(ALL_CORES, u64::MAX), None);
        assert_eq!(of("disks", 10), None);
    }
}
