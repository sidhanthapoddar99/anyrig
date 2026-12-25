//! What a server boots from: Ubuntu, Google's own image with the driver for a GPU, or what a person kept.

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::specs::Arch;
use serde::Deserialize;
use serde_json::Value;

use crate::{GoogleCloud, call::refused::Refused, price::types::Type};

/// The Ubuntu that every server gets. Its long support ends in 2031.
const UBUNTU: (&str, &str) = ("ubuntu-os-cloud", "ubuntu-2604-lts");
/// Ubuntu with the driver in it, because an install at the first boot takes minutes that bill.
const DRIVER: (&str, &str) = (
    "deeplearning-platform-release",
    "common-cu129-ubuntu-2404-nvidia-580",
);
const RIGHT: &str = "compute.images.getFromFamily";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Image {
    self_link: String,
    status: Option<String>,
    disk_size_gb: Option<String>,
}

pub(crate) struct Source {
    /// `sourceImage` or `sourceSnapshot`.
    pub(crate) field: &'static str,
    /// The address of exactly one image, so that the server names what it was made of.
    pub(crate) address: String,
    /// The disk cannot be smaller.
    pub(crate) least_gib: u64,
    /// Google's image asks a person before it takes the driver, unless the start says yes.
    pub(crate) asks_for_driver: bool,
}

impl GoogleCloud {
    async fn newest(&self, (project, family): (&str, &str)) -> Result<Option<Image>, Refused> {
        let path = format!("projects/{project}/global/images/family/{family}");
        self.caller.read_one(&path, RIGHT).await
    }

    /// How large a disk the image with the driver needs. Nothing when Google has no such image any more, and
    /// then no type with a GPU is offered.
    pub(crate) async fn gpu_disk(&self) -> Result<Option<u64>, Refused> {
        let image = self.newest(DRIVER).await?;
        Ok(image.and_then(|image| image.size()))
    }

    pub(crate) async fn source(&self, kind: &Type, own: Option<&str>) -> Result<Source, Refused> {
        if let Some(id) = own {
            return self.own_source(id).await;
        }
        let arch = match kind.arch() {
            Some(Arch::Arm) => "arm64",
            _ => "amd64",
        };
        let ubuntu = format!("{}-{arch}", UBUNTU.1);
        let (place, with_driver) = match kind.gpu {
            Some(_) => (DRIVER, true),
            None => ((UBUNTU.0, ubuntu.as_str()), false),
        };
        let image = self.newest(place).await?;
        // Never the plain image in its place: the GPU would bill and nothing could use it.
        let Some(image) = image else {
            let why = format!("Google has no image {} in the project {}", place.1, place.0);
            return Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix("Update anyrig, and report it if it stays: anyrig update")
                .into());
        };
        let least_gib = image
            .size()
            .filter(|_| image.status.as_deref() == Some("READY"));
        let Some(least_gib) = least_gib else {
            let why = format!("Google does not say that its image {} is ready", place.1);
            return Err(Failure::new(FailureKind::Unsupported, why).into());
        };
        Ok(Source {
            field: "sourceImage",
            address: image.self_link,
            least_gib,
            asks_for_driver: with_driver,
        })
    }

    /// An image or a snapshot of this project, by the ID that anyrig gave it.
    async fn own_source(&self, id: &str) -> Result<Source, Refused> {
        let kept = crate::kept::id::KeptId::read(id)?;
        let Some(found) = self.caller.kept_one(kept).await? else {
            let why = format!("{} is not there any more", kept.name);
            return Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix("Choose another image, or start without one")
                .into());
        };
        let size = found.gib();
        let (Some(least_gib), true) = (size, found.is_ready()) else {
            let why = format!("{} is not ready, so no server can start from it", kept.name);
            return Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix("Try again in a few minutes")
                .into());
        };
        Ok(Source {
            field: kept.source_field(),
            address: kept.path(),
            least_gib,
            asks_for_driver: false,
        })
    }
}

impl Image {
    fn size(&self) -> Option<u64> {
        let size: u64 = self.disk_size_gb.as_deref()?.parse().ok()?;
        (size > 0).then_some(size)
    }
}

/// A number that Google writes as a text.
pub(crate) fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}
