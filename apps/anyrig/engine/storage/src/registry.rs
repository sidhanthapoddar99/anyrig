//! The container registries of an account. They are only looked at: anyrig makes nothing there and deletes nothing.

use std::collections::BTreeMap;

use anyrig_provider_contract::ContainerImage;
use anyrig_types::cause::{Cause, Refusal};
use jiff::Timestamp;

use crate::Keeping;

/// One repository, summed up from its images.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub name: String,
    pub images: usize,
    /// Nothing when the provider does not say the size of one of them. A sum without it would look too small.
    pub bytes: Option<u64>,
    pub oldest: Option<Timestamp>,
    pub newest: Option<Timestamp>,
}

impl Keeping<'_> {
    /// Every container image of the account in this region.
    pub async fn container_images(&self, region: &str) -> Result<Vec<ContainerImage>, Refusal> {
        let registry = self.provider.registry().ok_or_else(|| {
            Refusal::new(
                Cause::Unsupported,
                format!(
                    "{} has no container registry with anyrig",
                    self.provider.name()
                ),
                "Name an account of another provider",
            )
        })?;
        Ok(registry.container_images(region).await?)
    }
}

/// The repositories that these images lie in, by their names.
pub fn by_repository(images: &[ContainerImage]) -> Vec<Repository> {
    let mut all: BTreeMap<&str, Repository> = BTreeMap::new();
    for image in images {
        let one = all.entry(&image.repository).or_insert_with(|| Repository {
            name: image.repository.clone(),
            images: 0,
            bytes: Some(0),
            oldest: None,
            newest: None,
        });
        one.images += 1;
        one.bytes = one
            .bytes
            .zip(image.bytes)
            .map(|(sum, its)| sum.saturating_add(its));
        if let Some(at) = image.pushed_at {
            one.oldest = Some(one.oldest.map_or(at, |oldest| oldest.min(at)));
            one.newest = Some(one.newest.map_or(at, |newest| newest.max(at)));
        }
    }
    all.into_values().collect()
}
