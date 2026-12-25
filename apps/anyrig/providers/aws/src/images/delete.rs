//! Deleting an image or a snapshot, and being certain that nothing of it bills any more.

use std::{
    collections::BTreeSet,
    sync::{Mutex, PoisonError},
};

use anyrig_provider_contract::{Failure, FailureKind, KeptKind};
use jiff::{SignedDuration, Timestamp};

use super::{KeptId, One, is_unknown};
use crate::{
    call::{Again, Caller, param},
    login::word,
    refused::Refused,
    server::is_id,
    xml,
};

/// For this long after it was made, "there is none" may be said of one that is there. AWS says no number.
const HIDES: SignedDuration = SignedDuration::from_hours(1);

/// What AWS said it deleted since this program began, by AWS's IDs. When AWS then knows no such thing, it is gone,
/// however new it was. The ID of a record stands for all snapshots of its image.
#[derive(Default)]
pub(crate) struct Deleted(Mutex<BTreeSet<String>>);

impl Deleted {
    fn add(&self, id: &str) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(id.to_owned());
    }

    fn has(&self, id: &str) -> bool {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.contains(id)
    }
}

impl Caller {
    /// Only what has the tag of its record is ever deleted, beside the proof that the caller holds, because an ID in a
    /// file can be changed.
    pub(super) async fn delete_kept(
        &self,
        kept: KeptId<'_>,
        parts: &[String],
    ) -> Result<(), Failure> {
        check(parts)?;
        let (one, _) = self.one(kept.region, kept.kind, kept.id).await?;
        let mut snapshots = parts.to_vec();
        let mut record = kept.record.map(str::to_owned);
        if let Some(one) = &one {
            let its = one.tags.kept().map(|its| its.as_str().to_owned());
            if its.is_none() || record.is_some() && record != its {
                let why = format!(
                    "{} has not the tag of its record, so it is not deleted",
                    kept.id
                );
                return Err(Failure::new(FailureKind::Unsupported, why));
            }
            record = its;
            // One that the record does not know yet, because the image was not finished when it was written.
            let more = one.snapshots.iter().filter(|id| !parts.contains(id));
            snapshots.extend(more.cloned());
        }
        match kept.kind {
            KeptKind::Snapshot => self.delete_snapshot(kept.region, kept.id).await?,
            KeptKind::Image if one.is_some_and(|one| one.state != "deregistered") => {
                let mut said = self.deregister(kept).await?;
                said.retain(|id| !snapshots.contains(id));
                snapshots.extend(said);
            }
            KeptKind::Image => {}
        }
        // What the image took with it is not there any more, and this says so by itself.
        for snapshot in &snapshots {
            self.delete_snapshot(kept.region, snapshot).await?;
        }
        match (kept.kind, record) {
            (KeptKind::Image, Some(record)) => self.delete_left(kept, snapshots, &record).await,
            _ => Ok(()),
        }
    }

    /// Deletes the image together with its snapshots. It gives back those that AWS names in its answer, because one of
    /// them can stay.
    async fn deregister(&self, kept: KeptId<'_>) -> Result<Vec<String>, Failure> {
        let params = vec![
            param("ImageId", kept.id),
            param("DeleteAssociatedSnapshots", "true"),
        ];
        let asked = self.ec2(kept.region, "DeregisterImage", &params, Again::WhenBusy);
        let said = match asked.await {
            Ok(said) => said,
            Err(no) if is_unknown(&no.code) => return Ok(Vec::new()),
            Err(no) => return Err(no.into()),
        };
        let results = said.read(|root| {
            let mut all = Vec::new();
            for one in xml::items(root, "deleteSnapshotResultSet").unwrap_or_default() {
                let id = xml::needed(one, "snapshotId")?.to_owned();
                if !is_id(&id, "snap-") {
                    return Err(format!("{id:?} is no ID of a snapshot"));
                }
                all.push((id, xml::text(one, "returnCode") == Some("success")));
            }
            Ok(all)
        })?;
        self.deleted.add(kept.id);
        let deleted = results.iter().filter(|(_, is_deleted)| *is_deleted);
        deleted.for_each(|(id, _)| self.deleted.add(id));
        Ok(results.into_iter().map(|(id, _)| id).collect())
    }

    /// Deletes what the image left and no list names, because it had no snapshot yet when somebody last looked at it.
    async fn delete_left(
        &self,
        kept: KeptId<'_>,
        mut known: Vec<String>,
        record: &str,
    ) -> Result<(), Failure> {
        // A tag alone can be copied, and AWS writes the image into the text of each snapshot that it makes for one.
        let left = self.left(kept, &known, record).await?.into_iter();
        let (own, others): (Vec<_>, Vec<_>) = left.partition(|one| one.is_of(kept.id));
        for one in own {
            self.delete_snapshot(kept.region, &one.id).await?;
            known.push(one.id);
        }
        if let Some(one) = others.first().filter(|_| known.is_empty()) {
            let why = format!(
                "Snapshot {} in {} has the tag of the image {} and costs money, and AWS does not say that it \
                 belongs to that image, so it is not deleted",
                one.id, kept.region, kept.id
            );
            let fix = format!(
                "Look at it, and take its tag off or {}",
                self.by_hand(kept.region, &one.id)
            );
            return Err(Failure::new(FailureKind::Unsupported, why).with_fix(fix));
        }
        if !known.is_empty() && known.iter().all(|id| self.deleted.has(id)) {
            self.deleted.add(record);
        }
        Ok(())
    }

    /// The snapshots of this record that are there beside the known ones. While no snapshot of the image is known, one
    /// with only the tag counts too, because it may be the one.
    async fn left(
        &self,
        kept: KeptId<'_>,
        known: &[String],
        record: &str,
    ) -> Result<Vec<One>, Refused> {
        let asked = self.with_record(kept.region, KeptKind::Snapshot, record);
        let mut found = asked.await?;
        found.retain(|one| !known.contains(&one.id) && (known.is_empty() || one.is_of(kept.id)));
        Ok(found)
    }

    fn by_hand(&self, region: &str, id: &str) -> String {
        format!(
            "delete it: aws ec2 delete-snapshot --snapshot-id {id} --region {} --profile {}",
            word(region),
            word(&self.login.profile)
        )
    }

    async fn delete_snapshot(&self, region: &str, id: &str) -> Result<(), Failure> {
        let params = vec![param("SnapshotId", id)];
        let asked = self.ec2(region, "DeleteSnapshot", &params, Again::WhenBusy);
        match asked.await {
            Ok(_) => {
                self.deleted.add(id);
                Ok(())
            }
            Err(no) if is_unknown(&no.code) => Ok(()),
            Err(no) => {
                let why = format!(
                    "Snapshot {id} in {region} is left and costs money: {}",
                    no.failure
                );
                let fix = if no.code == "InvalidSnapshot.InUse" {
                    "Another image needs it. Delete that image first".to_owned()
                } else {
                    format!("Try again, or {}", self.by_hand(region, id))
                };
                Err(Failure::new(no.failure.kind, why).with_fix(fix))
            }
        }
    }

    /// Only AWS's own word counts, for the thing itself and for each snapshot, by their own IDs. Of an image AWS must
    /// also show no snapshot that it left.
    pub(super) async fn kept_is_gone(
        &self,
        kept: KeptId<'_>,
        parts: &[String],
        since: Timestamp,
    ) -> Result<bool, Refused> {
        check(parts)?;
        let is_certain = |id: &str, now: Option<Timestamp>| {
            self.deleted.has(id) || now.is_some_and(|now| now.duration_since(since) > HIDES)
        };
        let things = parts.iter().map(|part| (KeptKind::Snapshot, part.as_str()));
        let mut said_at = None;
        for (kind, id) in std::iter::once((kept.kind, kept.id)).chain(things) {
            let (one, now) = self.one(kept.region, kind, id).await?;
            let is_gone =
                one.map_or_else(|| is_certain(id, now), |one| one.state == "deregistered");
            if !is_gone {
                return Ok(false);
            }
            said_at = now;
        }
        if kept.kind == KeptKind::Snapshot {
            return Ok(true);
        }
        // Without its record nobody can look for a snapshot that no list names.
        let Some(record) = kept.record else {
            return Ok(!parts.is_empty());
        };
        let left = self.left(kept, parts, record).await?;
        Ok(left.is_empty() && (!parts.is_empty() || is_certain(record, said_at)))
    }
}

impl One {
    /// Whether AWS says that it made this snapshot for this image.
    fn is_of(&self, image: &str) -> bool {
        let words = self.about.as_deref().unwrap_or_default();
        let mut words = words.split(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        words.any(|word| word == image)
    }
}

/// What goes into a request comes from a file that others may have changed.
fn check(parts: &[String]) -> Result<(), Failure> {
    match parts.iter().find(|part| !is_id(part, "snap-")) {
        Some(other) => {
            let why = format!("{other:?} is no ID of a snapshot at AWS");
            Err(Failure::new(FailureKind::Unsupported, why))
        }
        None => Ok(()),
    }
}
