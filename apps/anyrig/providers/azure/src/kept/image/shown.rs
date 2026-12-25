//! What is kept, as Azure shows it.
//!
//! An image is made in three steps: a snapshot, the name of the image, and its version. A program that is killed between
//! them leaves a part that bills, and nobody goes on with it. So a part is shown as the image that it was for, and as one
//! that failed once nobody can be at work on it any more.

use anyrig_provider_contract::{Failure, Kept, KeptKind};
use anyrig_types::id::RecordId;
use serde_json::Value;

use super::{API, HIDES, PART, Place};
use crate::{
    call::Caller,
    group::{DISKS_API, NAME, NO_THING, region, tags_of},
    refused::Refused,
    value::{at, text, time},
};

const GIB: u64 = 1 << 30;
const WHAT: &str = "list what is kept";

fn state(value: &Value) -> Option<&str> {
    text(value, "properties/provisioningState")
}

/// Azure gave it up. What there is of it can bill all the same.
fn has_failed(value: &Value) -> bool {
    matches!(state(value), Some("Failed" | "Canceled"))
}

impl Caller {
    pub(super) fn read_snapshot(&self, place: &Place, value: &Value) -> Kept {
        Kept {
            kind: KeptKind::Snapshot,
            id: place.as_kind(KeptKind::Snapshot).text(),
            name: tags_of(value).remove(NAME),
            region: place.region.clone(),
            tag: Some(place.tag.clone()),
            made_at: time(value, "properties/timeCreated"),
            bytes: at(value, "properties/diskSizeBytes").and_then(Value::as_u64),
            is_ready: state(value) == Some("Succeeded"),
            has_failed: has_failed(value),
            // Azure has no way to open one to everybody.
            is_public: Some(false),
            parts: Vec::new(),
        }
    }

    /// `version` is nothing while there is only a part of the image, and `snapshot` is the copy that it is made from.
    pub(super) fn read_image(
        &self,
        place: &Place,
        version: Option<&Value>,
        snapshot: Option<&Value>,
        is_public: Option<bool>,
    ) -> Kept {
        let of = |path: &str| version.and_then(|version| at(version, path));
        let gib = of("properties/storageProfile/osDiskImage/sizeInGB").and_then(Value::as_u64);
        let bytes = snapshot.and_then(|one| at(one, "properties/diskSizeBytes")?.as_u64());
        // The snapshot comes first, within moments of the question. The version can follow many minutes later.
        let began = snapshot.and_then(|one| time(one, "properties/timeCreated"));
        let published = "properties/publishingProfile/publishedDate";
        let made_at = began.or_else(|| version.and_then(|version| time(version, published)));
        let now = self.clock.now();
        let is_left = made_at.is_none_or(|made_at| now.duration_since(made_at) > HIDES);
        let name = version.or(snapshot).map(tags_of);
        Kept {
            kind: KeptKind::Image,
            id: place.as_kind(KeptKind::Image).text(),
            name: name.and_then(|mut tags| tags.remove(NAME)),
            region: place.region.clone(),
            tag: Some(place.tag.clone()),
            made_at,
            bytes: gib.and_then(|gib| gib.checked_mul(GIB)).or(bytes),
            is_ready: version.and_then(state) == Some("Succeeded"),
            has_failed: version.map_or(is_left, has_failed),
            is_public,
            // The copy that it was made from. Azure may still read it, so it goes only together with the image.
            parts: vec![place.as_kind(KeptKind::Snapshot).text()],
        }
    }

    /// Whether everybody can use the images of this region. They all lie in one gallery, and only that can be shared.
    async fn is_open(&self, region: &str) -> Result<Option<bool>, Refused> {
        // Without the question for it Azure leaves the sharing out of its answer.
        let path = format!("{}?{API}&$select=Permissions", self.gallery(region));
        let said = self.get(&path, "show who can use the images").await?;
        Ok(
            match text(&said.body, "properties/sharingProfile/permissions") {
                Some("Community") => Some(true),
                Some("Private" | "Groups") => Some(false),
                _ => None,
            },
        )
    }

    /// Only what lies in anyrig's own group. Another snapshot of the account shows in the list of everything.
    pub(crate) async fn kept_here(&self, place: &str) -> Result<Vec<Kept>, Failure> {
        let place = region(place)?;
        let list = async |path: String| match self.all(&path, WHAT).await {
            Err(no) if no.is_missing(NO_THING) => Ok(Vec::new()),
            other => other,
        };
        let group = self.images_group(place);
        let images = list(format!("{}/images?{API}", self.gallery(place))).await?;
        let snapshots = list(format!(
            "{group}/providers/Microsoft.Compute/snapshots?{DISKS_API}"
        ))
        .await?;
        let is_public = match images.is_empty() {
            true => None,
            false => self.is_open(place).await?,
        };
        let copy_of = |tag: &RecordId| {
            snapshots
                .iter()
                .find(|one| tag_of(one).as_ref() == Some(tag))
        };
        let its = |tag: RecordId| Place {
            kind: KeptKind::Image,
            region: place.to_owned(),
            tag,
        };
        let mut all = Vec::new();
        for its in images.iter().filter_map(tag_of).map(its) {
            let version = self.kept_thing(&self.version(&its), API).await?;
            all.push(self.read_image(&its, version.as_ref(), copy_of(&its.tag), is_public));
        }
        for snapshot in &snapshots {
            let Some(its) = tag_of(snapshot).map(its) else {
                continue;
            };
            if all.iter().any(|image| image.tag.as_ref() == Some(&its.tag)) {
                continue;
            }
            all.push(if tags_of(snapshot).contains_key(PART) {
                self.read_image(&its, None, Some(snapshot), Some(false))
            } else {
                self.read_snapshot(&its, snapshot)
            });
        }
        Ok(all)
    }
}

/// The record in the name of an image or a snapshot.
fn tag_of(value: &Value) -> Option<RecordId> {
    text(value, "name")?.parse().ok()
}
