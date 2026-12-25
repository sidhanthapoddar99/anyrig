//! A start from an own image, and what it costs to keep one.

use anyrig_provider_contract::{Failure, FailureKind, KeptKind};
use anyrig_types::{money::Usd, specs::Arch};
use serde_json::{Value, json};

use super::{API, Place};
use crate::{
    call::Caller,
    group::region,
    list::usd,
    refused::{Refused, unreadable},
    size::Size,
    value::{at, needed, text},
};

impl Caller {
    /// The image as the template takes it, once it is certain that a server of this size can boot from it.
    pub(crate) async fn own_image(
        &self,
        id: &str,
        size: &Size,
        region: &str,
        disk_gib: u32,
    ) -> Result<Value, Failure> {
        let place = Place::read(id)?;
        let refuse = |why: String| {
            Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix("Choose another size, or another image"))
        };
        if place.kind != KeptKind::Image {
            return refuse(format!(
                "{id} is a snapshot, and a server at Azure starts from an image"
            ));
        }
        if place.region != region {
            return refuse(format!("{id} is in {} and not in {region}", place.region));
        }
        let (definition, version) = (self.definition(&place), self.version(&place));
        let (definition, found) = tokio::try_join!(
            self.kept_thing(&definition, API),
            self.kept_thing(&version, API),
        )?;
        let (Some(definition), Some(found)) = (definition, found) else {
            return refuse(format!("Azure has no {id}"));
        };
        if text(&found, "properties/provisioningState") != Some("Succeeded") {
            return refuse(format!("{id} is not ready yet"));
        }
        let arch = match text(&definition, "properties/architecture") {
            Some("Arm64") => Arch::Arm,
            _ => Arch::X86,
        };
        if size.specs.arch != Some(arch) {
            return refuse(format!(
                "{id} is for {}, and {} has another processor",
                arch.word(),
                size.name
            ));
        }
        let generation = needed(&definition, "properties/hyperVGeneration", "show the image")?;
        let has = size.generations.as_deref().unwrap_or_default();
        if !has.split(',').any(|its| its.trim() == generation) {
            return refuse(format!(
                "{id} needs a size of generation {generation}, and {} is none",
                size.name
            ));
        }
        let gib =
            at(&found, "properties/storageProfile/osDiskImage/sizeInGB").and_then(Value::as_u64);
        if gib.is_some_and(|gib| gib > disk_gib.into()) {
            return refuse(format!(
                "{id} needs a disk of at least {} GiB",
                gib.unwrap_or_default()
            ));
        }
        Ok(json!({ "id": version }))
    }

    /// The dearest price of a snapshot on standard disks in one place. Which of them Azure takes for a copy
    /// depends on the disk, and an amount for a cap is better too high than too low.
    pub(crate) async fn kept_gib_month(&self, place: &str) -> Result<Usd, Refused> {
        let place = region(place)?;
        let filter = format!(
            "serviceName eq 'Storage' and armRegionName eq '{place}' and priceType eq 'Consumption' and \
             contains(meterName, 'Snapshots')"
        );
        let lines = self.lines(&filter).await?;
        let now = self.clock.now();
        let is_one = |line: &&crate::list::Line| {
            line.product().starts_with("Standard ")
                && line.product().ends_with("Managed Disks")
                && line.sku().contains("LRS")
        };
        let prices = lines.iter().filter(is_one);
        let most = prices
            .filter_map(|line| line.first_price("1 GB/Month", now))
            .max();
        let most = most.and_then(|most| usd(most.into()));
        most.ok_or_else(|| unreadable("show the price of a snapshot", "its list has none"))
    }
}
