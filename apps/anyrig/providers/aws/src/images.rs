//! What is kept of a server after its end: an image to start from, or a snapshot of its disk. Both bill until somebody
//! deletes them. An image is only a name for its snapshots, which go on billing when the image alone is deleted.

mod delete;
mod make;
mod own;

use std::collections::BTreeSet;

use anyrig_provider_contract::{Failure, FailureKind, Images, Kept, KeptKind, Label};
use anyrig_types::{id::RecordId, money::Usd};
use async_trait::async_trait;
use jiff::Timestamp;
use roxmltree::Node;

use crate::{
    Aws,
    call::{Again, Caller, Params, filters, param},
    refused::{Refused, unreadable},
    server::is_id,
    tags::{self, Tags},
    xml::{self, Unreadable},
};

pub(crate) use delete::Deleted;

const GIB: u64 = 1 << 30;

/// The ID of an image or a snapshot, with its region in front, because AWS finds it only there.
///
/// An image has the ID of its record behind, such as `eu-west-1/ami-0123456789abcdef0/rec_…`. Its snapshots carry that
/// as their tag, and once the image is gone nothing else tells which snapshots it left.
#[derive(Clone, Copy, Debug)]
pub(crate) struct KeptId<'a> {
    pub(crate) region: &'a str,
    pub(crate) id: &'a str,
    pub(crate) kind: KeptKind,
    /// `None` for a snapshot, and for an image that anyrig did not make.
    pub(crate) record: Option<&'a str>,
}

impl<'a> KeptId<'a> {
    pub(crate) fn read(text: &'a str) -> Result<Self, Failure> {
        let parts = || {
            let (region, rest) = text.split_once('/')?;
            let (id, record) = match rest.split_once('/') {
                Some((id, record)) => (id, Some(record)),
                None => (rest, None),
            };
            let is_record = record.is_none_or(|record| record.parse::<RecordId>().is_ok());
            let kind = match id {
                _ if is_id(id, "ami-") && is_record => KeptKind::Image,
                _ if is_id(id, "snap-") && record.is_none() => KeptKind::Snapshot,
                _ => return None,
            };
            Some(Self {
                region,
                id,
                kind,
                record,
            })
        };
        parts().ok_or_else(|| {
            let why = format!("{text:?} is no ID of an image or a snapshot at AWS");
            Failure::new(FailureKind::Unsupported, why)
        })
    }
}

/// An image or a snapshot, as AWS describes it.
#[derive(Clone, Debug)]
pub(crate) struct One {
    pub(crate) id: String,
    kind: KeptKind,
    /// AWS's own word, such as `available` or `completed`.
    pub(crate) state: String,
    owner: String,
    arch: Option<String>,
    root: Option<String>,
    /// The size of all its disks, in GB.
    gib: Option<u64>,
    made_at: Option<Timestamp>,
    name: Option<String>,
    pub(crate) tags: Tags,
    /// The snapshots below an image.
    pub(crate) snapshots: Vec<String>,
    /// How many disks of its own a server from this image gets.
    disks: usize,
    /// What AWS bills for a server from this image, in its own words, such as [`PLAIN`].
    billed_as: String,
    /// AWS's own text about a snapshot. It names the image that the snapshot was made for.
    about: Option<String>,
    /// Whether every account can use it. AWS says it with an image and not with a snapshot.
    is_public: Option<bool>,
}

/// Linux without a fee for the system or for a product. Only that has the price that anyrig knows.
const PLAIN: &str = "Linux/UNIX, RunInstances";

impl One {
    fn image(item: Node<'_, '_>) -> Result<Self, Unreadable> {
        let id = xml::needed(item, "imageId")?.to_owned();
        if !is_id(&id, "ami-") {
            return Err(format!("{id:?} is no ID of an image"));
        }
        let (mut snapshots, mut gib, mut disks) = (Vec::new(), Some(0_u64), 0);
        for disk in xml::items(item, "blockDeviceMapping").unwrap_or_default() {
            // Storage that belongs to the type of the server has none of it.
            let Some(ebs) = xml::child(disk, "ebs") else {
                continue;
            };
            disks += 1;
            snapshots.extend(xml::text(ebs, "snapshotId").map(str::to_owned));
            let size = xml::text(ebs, "volumeSize").and_then(|size| size.parse().ok());
            gib = gib
                .zip(size)
                .and_then(|(all, one): (u64, u64)| all.checked_add(one));
        }
        let word = |name: &str| xml::text(item, name).unwrap_or("not known");
        let mut billed_as = format!("{}, {}", word("platformDetails"), word("usageOperation"));
        for product in xml::items(item, "productCodes").unwrap_or_default() {
            let code = xml::text(product, "productCode").unwrap_or("not known");
            billed_as.push_str(&format!(", product {code}"));
        }
        let tags = Tags::read(item)?;
        Ok(Self {
            kind: KeptKind::Image,
            state: xml::needed(item, "imageState")?.to_owned(),
            owner: xml::needed(item, "imageOwnerId")?.to_owned(),
            arch: xml::text(item, "architecture").map(str::to_owned),
            root: xml::text(item, "rootDeviceName").map(str::to_owned),
            // While AWS makes it, it has no disks yet.
            gib: gib.filter(|gib| *gib > 0),
            made_at: xml::text(item, "creationDate").and_then(|time| time.parse().ok()),
            name: tags
                .get("Name")
                .or(xml::text(item, "name"))
                .map(str::to_owned),
            id,
            tags,
            snapshots,
            disks,
            billed_as,
            about: None,
            is_public: xml::text(item, "isPublic").and_then(|word| word.parse().ok()),
        })
    }

    fn snapshot(item: Node<'_, '_>) -> Result<Self, Unreadable> {
        let id = xml::needed(item, "snapshotId")?.to_owned();
        if !is_id(&id, "snap-") {
            return Err(format!("{id:?} is no ID of a snapshot"));
        }
        let tags = Tags::read(item)?;
        Ok(Self {
            id,
            kind: KeptKind::Snapshot,
            state: xml::needed(item, "status")?.to_owned(),
            owner: xml::needed(item, "ownerId")?.to_owned(),
            arch: None,
            root: None,
            gib: xml::text(item, "volumeSize").and_then(|size| size.parse().ok()),
            made_at: xml::text(item, "startTime").and_then(|time| time.parse().ok()),
            name: tags.get("Name").map(str::to_owned),
            tags,
            snapshots: Vec::new(),
            disks: 1,
            billed_as: String::new(),
            about: xml::text(item, "description").map(str::to_owned),
            is_public: None,
        })
    }

    pub(crate) fn is_ready(&self) -> bool {
        match self.kind {
            KeptKind::Image => self.state == "available",
            KeptKind::Snapshot => self.state == "completed",
        }
    }

    /// AWS gave it up. What it made so far may bill all the same.
    pub(crate) fn has_failed(&self) -> bool {
        ["failed", "error", "invalid"].contains(&self.state.as_str())
    }

    /// The size is that of the whole disk. AWS bills only the blocks that hold something, and says nowhere cheaply how
    /// many those are, so this is the most that it can be.
    pub(crate) fn kept(self, region: &str) -> Kept {
        let tag = self.tags.kept();
        let record = tag.as_ref().filter(|_| self.kind == KeptKind::Image);
        let record = record.map_or_else(String::new, |record| format!("/{}", record.as_str()));
        Kept {
            kind: self.kind,
            id: format!("{region}/{}{record}", self.id),
            tag,
            is_ready: self.is_ready(),
            has_failed: self.has_failed(),
            is_public: self.is_public,
            name: self.name,
            region: region.to_owned(),
            made_at: self.made_at,
            bytes: self.gib.and_then(|gib| gib.checked_mul(GIB)),
            parts: self.snapshots,
        }
    }
}

fn action(kind: KeptKind) -> &'static str {
    match kind {
        KeptKind::Image => "DescribeImages",
        KeptKind::Snapshot => "DescribeSnapshots",
    }
}

fn read(kind: KeptKind, root: Node<'_, '_>) -> Result<Vec<One>, Unreadable> {
    match kind {
        KeptKind::Image => xml::items(root, "imagesSet")?
            .into_iter()
            .map(One::image)
            .collect(),
        KeptKind::Snapshot => xml::items(root, "snapshotSet")?
            .into_iter()
            .map(One::snapshot)
            .collect(),
    }
}

impl Caller {
    /// The images or the snapshots that this question finds.
    pub(crate) async fn those(
        &self,
        region: &str,
        kind: KeptKind,
        params: Params,
    ) -> Result<Vec<One>, Refused> {
        self.all(region, action(kind), params, |root| read(kind, root))
            .await
    }

    /// Those of this account that have the tag of this record.
    pub(crate) async fn with_record(
        &self,
        region: &str,
        kind: KeptKind,
        record: &str,
    ) -> Result<Vec<One>, Refused> {
        let name = format!("tag:{}", tags::KEPT);
        let mut params = filters(&[(&name, &[record])]);
        params.push(param("Owner.1", "self"));
        let mut found = self.those(region, kind, params).await?;
        found.retain(|one| one.tags.kept().is_some_and(|its| its.as_str() == record));
        Ok(found)
    }

    /// The snapshots of this account that every other account can use. AWS says it in no list of all of them, only in
    /// the answer to this question.
    async fn open_to_all(&self, region: &str) -> Result<BTreeSet<String>, Refused> {
        let params = vec![param("Owner.1", "self"), param("RestorableBy.1", "all")];
        let open = self.those(region, KeptKind::Snapshot, params).await?;
        Ok(open.into_iter().map(|one| one.id).collect())
    }

    /// A snapshot below an image stands only among the parts of that image, or its bytes would count twice. What is
    /// in an image can be read by everybody as soon as one of its snapshots can.
    pub(crate) async fn all_kept(&self, region: &str) -> Result<Vec<Kept>, Refused> {
        let own = || vec![param("Owner.1", "self")];
        let (images, snapshots, open) = tokio::try_join!(
            self.those(region, KeptKind::Image, own()),
            self.those(region, KeptKind::Snapshot, own()),
            self.open_to_all(region),
        )?;
        let below = images.iter().flat_map(|image| image.snapshots.clone());
        let below: BTreeSet<_> = below.collect();
        let alone = snapshots.into_iter().filter(|one| !below.contains(&one.id));
        let all = images.into_iter().chain(alone);
        let all = all.map(|mut one| {
            let is_open =
                open.contains(&one.id) || one.snapshots.iter().any(|id| open.contains(id));
            one.is_public = match one.kind {
                _ if is_open => Some(true),
                KeptKind::Image => one.is_public,
                KeptKind::Snapshot => Some(false),
            };
            one.kept(region)
        });
        Ok(all.collect())
    }

    /// The one with this ID, and when AWS said it by its own clock. `None` when AWS knows none, which it also says of
    /// one that is only a moment old.
    pub(crate) async fn one(
        &self,
        region: &str,
        kind: KeptKind,
        id: &str,
    ) -> Result<(Option<One>, Option<Timestamp>), Refused> {
        let name = match kind {
            KeptKind::Image => "ImageId.1",
            KeptKind::Snapshot => "SnapshotId.1",
        };
        let params = vec![param(name, id)];
        let asked = self.ec2(region, action(kind), &params, Again::WhenBusy);
        let said = match asked.await {
            Ok(said) => said,
            Err(no) if is_unknown(&no.code) => return Ok((None, no.date)),
            Err(other) => return Err(other),
        };
        let mut found = said.read(|root| read(kind, root))?;
        let one = found.pop();
        if !found.is_empty() || one.as_ref().is_some_and(|one| one.id != id) {
            return Err(unreadable(action(kind), "it is about another one"));
        }
        Ok((one, said.date))
    }
}

pub(crate) fn is_unknown(code: &str) -> bool {
    [
        "InvalidAMIID.NotFound",
        "InvalidAMIID.Unavailable",
        "InvalidSnapshot.NotFound",
    ]
    .contains(&code)
}

#[async_trait]
impl Images for Aws {
    async fn keep(&self, server: &str, kind: KeptKind, label: &Label) -> Result<Kept, Failure> {
        self.caller.keep(server, kind, label).await
    }

    async fn kept(&self, region: &str) -> Result<Vec<Kept>, Failure> {
        Ok(self.caller.all_kept(region).await?)
    }

    async fn delete_kept(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        self.caller.delete_kept(KeptId::read(id)?, parts).await
    }

    async fn kept_is_gone(
        &self,
        id: &str,
        parts: &[String],
        since: Timestamp,
    ) -> Result<bool, Failure> {
        let id = KeptId::read(id)?;
        Ok(self.caller.kept_is_gone(id, parts, since).await?)
    }

    async fn kept_price(&self, region: &str) -> Result<Usd, Failure> {
        let beside = self.caller.beside(&self.prices, region).await?;
        beside.snapshot_gib_month.ok_or_else(|| {
            let why = format!("AWS's list has no single price for a snapshot in {region}");
            Failure::new(FailureKind::NoAnswer, why)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_of_an_image_names_its_record() {
        let record = RecordId::from_parts(1, [7; 10]);
        let text = format!("eu-west-1/ami-0a1b2c3d4e5f60718/{}", record.as_str());
        let id = KeptId::read(&text).expect("an image");
        assert_eq!((id.id, id.kind), ("ami-0a1b2c3d4e5f60718", KeptKind::Image));
        assert_eq!(id.record, Some(record.as_str()));
        let foreign = KeptId::read("eu-west-1/ami-0a1b2c3d4e5f60718").expect("an image");
        assert_eq!(foreign.record, None);
        for other in [
            "ami-0a1b2c3d4e5f60718",
            "eu-west-1/ami-0a1b2c3d4e5f60718/",
            "eu-west-1/ami-0a1b2c3d4e5f60718/mine",
            "eu-west-1/snap-0a1b2c3d4e5f60718/rec_x",
        ] {
            assert!(KeptId::read(other).is_err(), "{other}");
        }
    }
}
