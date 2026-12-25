//! Snapshots and images: what is kept of a server after its end.
//!
//! All of them lie in one group for each region, outside every group of a server, so the end of a server never
//! deletes one. An image is a version in a gallery there, because the older kind of image knows no ARM
//! processors. Its name is the ID of its record, which is never used twice.

mod boot;
mod make;
mod shown;

use anyrig_provider_contract::{Failure, FailureKind, Images, Kept, KeptKind, Label};
use anyrig_types::{id::RecordId, money::Usd};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::{
    Azure,
    call::Caller,
    group::{DISKS_API, Id, NO_THING, TAG, region, tags_of},
    refused::Refused,
};

const API: &str = "api-version=2024-03-03";
/// Every image has exactly one version.
const VERSION: &str = "1.0.0";
const PAUSE: SignedDuration = SignedDuration::from_secs(5);
/// How long one step may take before the answer is "cannot tell".
const LONGEST: SignedDuration = SignedDuration::from_mins(8);
/// As with a server: until then a 404 can be about something that is still coming.
const HIDES: SignedDuration = SignedDuration::from_mins(15);
/// The tag of a snapshot that is only a part of an image. A program that was killed can leave it without its image, and
/// then it still says whose cost it is.
const PART: &str = "anyrig-part-of";

/// The ID of something kept: `image/eastus/rec_…` or `snapshot/eastus/rec_…`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    kind: KeptKind,
    region: String,
    tag: RecordId,
}

impl Place {
    fn read(text: &str) -> Result<Self, Failure> {
        let read = || {
            let mut words = text.splitn(3, '/');
            let kind = match words.next()? {
                "image" => KeptKind::Image,
                "snapshot" => KeptKind::Snapshot,
                _ => return None,
            };
            Some(Self {
                kind,
                region: region(words.next()?).ok()?.to_owned(),
                tag: words.next()?.parse().ok()?,
            })
        };
        read().ok_or_else(|| {
            let why = format!("{text:?} is no snapshot and no image that anyrig keeps at Azure");
            Failure::new(FailureKind::Unsupported, why)
        })
    }

    fn text(&self) -> String {
        let kind = match self.kind {
            KeptKind::Image => "image",
            KeptKind::Snapshot => "snapshot",
        };
        format!("{kind}/{}/{}", self.region, self.tag)
    }

    fn as_kind(&self, kind: KeptKind) -> Self {
        Self {
            kind,
            ..self.clone()
        }
    }
}

/// The ID of a snapshot that anyrig keeps, by its path in small letters. `None` for every other one.
pub(crate) fn snapshot_id(path: &str) -> Option<String> {
    let (group, name) = path.split_once("/providers/microsoft.compute/snapshots/")?;
    let (_, region) = group.rsplit_once("/resourcegroups/anyrig-images-")?;
    let place = Place {
        kind: KeptKind::Snapshot,
        region: region.to_owned(),
        tag: name.parse().ok()?,
    };
    Some(place.text())
}

impl Caller {
    fn images_group(&self, region: &str) -> String {
        format!(
            "{}/resourcegroups/anyrig-images-{region}",
            self.subscription()
        )
    }

    fn gallery(&self, region: &str) -> String {
        let group = self.images_group(region);
        format!("{group}/providers/Microsoft.Compute/galleries/anyrig_{region}")
    }

    fn definition(&self, place: &Place) -> String {
        format!("{}/images/{}", self.gallery(&place.region), place.tag)
    }

    fn version(&self, place: &Place) -> String {
        format!("{}/versions/{VERSION}", self.definition(place))
    }

    fn snapshot(&self, place: &Place) -> String {
        let group = self.images_group(&place.region);
        format!(
            "{group}/providers/Microsoft.Compute/snapshots/{}",
            place.tag
        )
    }

    /// `None` only when Azure says that it is not there.
    async fn kept_thing(&self, path: &str, api: &str) -> Result<Option<Value>, Refused> {
        match self
            .get(&format!("{path}?{api}"), "show what is kept")
            .await
        {
            Ok(said) => Ok(Some(said.body)),
            Err(no) if no.is_missing(NO_THING) => Ok(None),
            Err(other) => Err(other),
        }
    }

    /// The paths of all that is deleted with this, in the order in which Azure lets go of them.
    fn paths(
        &self,
        place: &Place,
        parts: &[String],
    ) -> Result<Vec<(String, &'static str)>, Failure> {
        let mut paths = match place.kind {
            KeptKind::Image => vec![(self.version(place), API), (self.definition(place), API)],
            KeptKind::Snapshot => vec![(self.snapshot(place), DISKS_API)],
        };
        for part in parts {
            let part = Place::read(part)?;
            paths.push((self.snapshot(&part), DISKS_API));
        }
        Ok(paths)
    }

    async fn delete_thing(&self, place: &Place, parts: &[String]) -> Result<(), Failure> {
        for (path, api) in self.paths(place, parts)? {
            self.delete_path(place, &path, api).await?;
        }
        Ok(())
    }

    async fn delete_path(&self, place: &Place, path: &str, api: &str) -> Result<(), Failure> {
        let begun = self.clock.now();
        let mut is_asked = false;
        while self.clock.now().duration_since(begun) < LONGEST {
            let Some(found) = self.kept_thing(path, api).await? else {
                return Ok(());
            };
            if tags_of(&found).get(TAG).map(String::as_str) != Some(place.tag.as_str()) {
                let why =
                    format!("{path} does not carry the tag of its record, so it is not deleted");
                return Err(Failure::new(FailureKind::NotAllowed, why)
                    .with_fix("Look at it in the Azure portal, and delete it there"));
            }
            if !is_asked {
                let what = "delete what is kept";
                self.change("DELETE", &format!("{path}?{api}"), None, what)
                    .await?;
                self.saw_leaving(&place.tag);
                is_asked = true;
            }
            self.clock.sleep(PAUSE).await;
        }
        let why = format!("Azure has not deleted {path} yet, so it may still cost money");
        Err(Failure::new(FailureKind::NoAnswer, why))
    }
}

#[async_trait]
impl Images for Azure {
    async fn keep(&self, server: &str, kind: KeptKind, label: &Label) -> Result<Kept, Failure> {
        self.caller.keep_disk(&Id::read(server)?, kind, label).await
    }

    async fn kept(&self, region: &str) -> Result<Vec<Kept>, Failure> {
        self.caller.kept_here(region).await
    }

    async fn delete_kept(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        self.caller.delete_thing(&Place::read(id)?, parts).await
    }

    async fn kept_is_gone(
        &self,
        id: &str,
        parts: &[String],
        since: Timestamp,
    ) -> Result<bool, Failure> {
        let place = Place::read(id)?;
        for (path, api) in self.caller.paths(&place, parts)? {
            if self.caller.kept_thing(&path, api).await?.is_some() {
                return Ok(false);
            }
        }
        let is_long_ago = self.caller.clock.now().duration_since(since) > HIDES;
        Ok(is_long_ago || self.caller.has_seen_leaving(&place.tag))
    }

    async fn kept_price(&self, region: &str) -> Result<Usd, Failure> {
        Ok(self.caller.kept_gib_month(region).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_names_only_what_anyrig_keeps() {
        let tag = "rec_00000000000000000000000000";
        for id in [
            format!("image/eastus/{tag}"),
            format!("snapshot/eastus/{tag}"),
        ] {
            assert_eq!(Place::read(&id).expect("an ID").text(), id);
        }
        for wrong in [
            "",
            "image/eastus",
            &format!("disk/eastus/{tag}"),
            &format!("image/../{tag}"),
            &format!("image/eastus/{tag}/versions"),
        ] {
            assert!(Place::read(wrong).is_err(), "{wrong}");
        }
    }
}
