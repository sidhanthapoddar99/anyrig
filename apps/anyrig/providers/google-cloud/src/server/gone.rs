//! Being certain that a server is gone, and what Google says why.

use anyrig_provider_contract::{Failure, FailureKind, WhyGone};
use anyrig_types::id::RecordId;
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::Value;

use crate::{
    call::{COMPUTE, Caller, refused::Refused, words::encoded},
    server::{Disk, Id, labels, region_of},
};

/// For this long after a start, "there is no such server" may be said of one that is still being made. Google
/// names no number. Sooner it counts only together with Google's own record that it deleted the server.
const HIDES: SignedDuration = SignedDuration::from_mins(5);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Operation {
    operation_type: Option<String>,
    target_id: Option<String>,
    status: Option<String>,
    error: Option<Value>,
}

impl Caller {
    /// Only Google's own word counts: neither the server nor any of its disks is known by its number, and the
    /// start is long ago or Google shows that it deleted the server.
    pub(crate) async fn is_gone(
        &self,
        id: Id<'_>,
        parts: &[String],
        since: Timestamp,
    ) -> Result<bool, Refused> {
        if self.server(id).await?.is_some() {
            return Ok(false);
        }
        for part in parts {
            if self.disk(Id::read(part)?).await?.is_some() {
                return Ok(false);
            }
        }
        // By Google's clock, because this computer's may be wrong.
        let now = self.google_time().await?;
        if now.is_some_and(|now| now.duration_since(since) > HIDES) {
            return Ok(true);
        }
        let operations = self.operations(id).await?;
        Ok(operations.iter().any(Operation::has_deleted))
    }

    /// Refuses with the name of a disk that a start left without a server. It is not deleted here, because the
    /// start may still be at work on it, and who only looks for a server has no proof that the disk is ours.
    pub(crate) async fn no_disk_is_left(
        &self,
        tag: &RecordId,
        region: &str,
    ) -> Result<(), Refused> {
        let filter = format!("labels.{}={tag}", labels::SERVER);
        let right = "compute.disks.list";
        let disks: Vec<(String, Disk)> = self.everywhere("disks", Some(&filter), right).await?;
        let left = disks.iter().find(|(zone, disk)| {
            region_of(zone) == region && labels::tag(&disk.labels).as_ref() == Some(tag)
        });
        let Some((zone, disk)) = left else {
            return Ok(());
        };
        let project = self.login.project().await?;
        let why = format!(
            "Google shows no server of the start {tag}, but it shows its disk {}, and that costs money",
            disk.id(project, zone)
        );
        let fix = format!(
            "Try again in a few minutes. If it stays, delete it: gcloud compute disks delete {} --zone={zone} \
             --project={project}",
            disk.name
        );
        Err(Failure::new(FailureKind::NoAnswer, why)
            .with_fix(fix)
            .into())
    }

    /// What Google did with this server.
    async fn operations(&self, id: Id<'_>) -> Result<Vec<Operation>, Refused> {
        let filter = encoded(&format!("targetId={}", id.number));
        let path = format!(
            "/compute/v1/projects/{}/zones/{}/operations?maxResults=500&filter={filter}",
            id.project, id.zone
        );
        let right = "compute.zoneOperations.list";
        let mut all: Vec<Operation> = Vec::new();
        let take = |page: &Value| crate::call::lists::read_all(&page["items"], right, &mut all);
        self.pages(COMPUTE, &path, right, take).await?;
        // The filter is only a first cut.
        all.retain(|one| one.target_id.as_deref() == Some(id.number));
        Ok(all)
    }

    pub(crate) async fn why_gone(&self, id: Id<'_>) -> Result<WhyGone, Refused> {
        self.own(id).await?;
        let operations = self.operations(id).await?;
        let word = |operation: &Operation| operation.operation_type.clone();
        if operations.iter().any(Operation::is_taken_back) {
            return Ok(WhyGone::TakenBack);
        }
        if operations.iter().any(Operation::has_deleted) {
            return Ok(WhyGone::Ended);
        }
        // Google's word for an end at the set time is not documented, so it is passed on and not guessed.
        let mut said = operations.iter().filter_map(word);
        Ok(WhyGone::CannotTell(
            said.rfind(|word| word != "insert" && word != "setLabels"),
        ))
    }

    /// Whether Google took this Spot server back.
    pub(crate) async fn is_taken_back(&self, id: Id<'_>) -> Result<bool, Refused> {
        let operations = self.operations(id).await?;
        Ok(operations.iter().any(Operation::is_taken_back))
    }
}

impl Operation {
    fn is(&self, word: &str) -> bool {
        self.operation_type.as_deref() == Some(word)
    }

    fn has_deleted(&self) -> bool {
        self.is("delete") && self.status.as_deref() == Some("DONE") && self.error.is_none()
    }

    fn is_taken_back(&self) -> bool {
        self.is("compute.instances.preempted")
    }
}
