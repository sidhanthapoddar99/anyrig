//! The container registry of the fake cloud.

use anyrig_provider_contract::ContainerImage;
use jiff::SignedDuration;

use crate::cloud::Cloud;

impl Cloud {
    /// Two repositories, one of them with an old image that nobody uses any more.
    pub(crate) fn container_images(&self) -> Vec<ContainerImage> {
        let image =
            |repository: &str, tag: &str, letter: &str, gib: u64, days: i64| ContainerImage {
                repository: repository.to_owned(),
                digest: format!("sha256:{}", letter.repeat(64)),
                tags: vec![tag.to_owned()],
                bytes: Some(gib << 30),
                pushed_at: Some(self.now - SignedDuration::from_hours(24 * days)),
            };
        vec![
            image("trainer", "v2", "a", 4, 3),
            image("trainer", "v1", "b", 3, 200),
            image("viewer", "latest", "c", 1, 10),
        ]
    }
}
