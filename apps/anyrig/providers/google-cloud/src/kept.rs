//! Images and snapshots: what stays of a server's disk, and bills until somebody deletes it.

pub(crate) mod bucket;
pub(crate) mod buckets;
pub(crate) mod id;
mod life;
pub(crate) mod narrow;
pub(crate) mod pieces;
pub(crate) mod registry;

use anyrig_provider_contract::{Failure, FailureKind, Images, Kept, KeptKind, Label, Seen, Thing};
use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    GoogleCloud,
    call::{
        Again, Caller,
        refused::{Refused, unreadable},
        words::{encoded, is_number},
    },
    kept::id::{KeptId, list_of, word_of},
    server::{Id, boot::request_id, labels},
    zones::shows_in,
};

/// For this long after it was made, "there is none" may be said of one that is still being made.
const HIDES: SignedDuration = SignedDuration::from_mins(5);
/// Google's words for everybody, and for everybody with some Google account.
const EVERYBODY: [&str; 2] = ["allUsers", "allAuthenticatedUsers"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Found {
    id: String,
    name: String,
    status: Option<String>,
    description: Option<String>,
    creation_timestamp: Option<Timestamp>,
    #[serde(default)]
    labels: labels::Labels,
    #[serde(default)]
    storage_locations: Vec<String>,
    disk_size_gb: Option<String>,
    /// What an image bills for.
    archive_size_bytes: Option<String>,
    /// What a snapshot bills for.
    storage_bytes: Option<String>,
}

impl Found {
    pub(crate) fn is_ready(&self) -> bool {
        self.status.as_deref() == Some("READY")
    }

    pub(crate) fn gib(&self) -> Option<u64> {
        self.disk_size_gb.as_deref()?.parse().ok()
    }

    fn is_in(&self, region: &str) -> bool {
        let mut places = self.storage_locations.iter();
        places.any(|place| shows_in(place, region))
    }

    fn bytes(&self) -> Option<u64> {
        let text = self
            .archive_size_bytes
            .as_ref()
            .or(self.storage_bytes.as_ref());
        text?.parse().ok()
    }

    fn kept(self, kind: KeptKind, project: &str, region: &str, is_public: Option<bool>) -> Kept {
        Kept {
            kind,
            id: format!("{project}/{}/{}/{}", word_of(kind), self.name, self.id),
            region: region.to_owned(),
            tag: labels::tag(&self.labels),
            made_at: self.creation_timestamp,
            bytes: self.bytes(),
            is_ready: self.is_ready(),
            has_failed: self.status.as_deref() == Some("FAILED"),
            is_public,
            name: self
                .description
                .filter(|text| !text.is_empty())
                .or(Some(self.name)),
            // Google keeps each of them whole by itself, so there is nothing below it that bills.
            parts: Vec::new(),
        }
    }
}

impl Caller {
    async fn found(&self, kind: KeptKind) -> Result<Vec<Found>, Refused> {
        let project = self.login.project().await?;
        let (list, right) = (list_of(kind), listing_right(kind));
        let path = format!("projects/{project}/global/{list}?maxResults=500");
        self.list(&path, right).await
    }

    /// Whether everybody can use it. Google says it in no list, so each one is asked about alone, and only those of
    /// anyrig. `None` where nobody says it: of another one, and to a login that may not read it.
    async fn is_open(&self, kind: KeptKind, one: &Found) -> Result<Option<bool>, Refused> {
        if labels::tag(&one.labels).is_none() {
            return Ok(None);
        }
        let project = self.login.project().await?;
        let path = format!(
            "projects/{project}/global/{}/{}/getIamPolicy",
            list_of(kind),
            encoded(&one.name)
        );
        let right = match kind {
            KeptKind::Image => "compute.images.getIamPolicy",
            KeptKind::Snapshot => "compute.snapshots.getIamPolicy",
        };
        match self.read::<Value>(&path, right).await {
            Ok(policy) => Ok(Some(names_everybody(&policy))),
            Err(no) if no.is_missing() || no.failure.kind == FailureKind::NotAllowed => Ok(None),
            Err(no) => Err(no),
        }
    }

    /// The one with the name of this record, whatever came of it.
    async fn kept_of(&self, kind: KeptKind, label: &Label) -> Result<Option<Found>, Refused> {
        let project = self.login.project().await?;
        let name = labels::google_name(&label.tag);
        let path = format!("projects/{project}/global/{}/{name}", list_of(kind));
        let found: Option<Found> = self.read_one(&path, reading_right(kind)).await?;
        Ok(found.filter(|found| labels::tag(&found.labels).as_ref() == Some(&label.tag)))
    }

    /// The one that has this name and this number.
    pub(crate) async fn kept_one(&self, id: KeptId<'_>) -> Result<Option<Found>, Refused> {
        let project = self.login.project().await?;
        if id.project != project {
            let why = format!(
                "{} is in the project {}, not in {project}",
                id.name, id.project
            );
            return Err(Failure::new(FailureKind::NotAllowed, why).into());
        }
        let found: Option<Found> = self.read_one(&id.path(), reading_right(id.kind)).await?;
        Ok(found.filter(|found| found.id == id.number))
    }

    /// For the list of everything that costs money.
    pub(crate) async fn all_kept(&self, region: &str) -> Result<Vec<Seen>, Refused> {
        let project = self.login.project().await?;
        let mut seen = Vec::new();
        for (kind, thing) in [
            (KeptKind::Image, Thing::Image),
            (KeptKind::Snapshot, Thing::Snapshot),
        ] {
            let all = self.found(kind).await?.into_iter();
            seen.extend(all.filter(|one| one.is_in(region)).map(|one| {
                let state = labels::small(one.status.as_deref());
                let kept = one.kept(kind, project, region, None);
                Seen {
                    thing,
                    id: kept.id,
                    tag: kept.tag,
                    pending: false,
                    name: kept.name,
                    project: None,
                    server_type: None,
                    state,
                    started_at: kept.made_at,
                    planned_end: None,
                    bytes: kept.bytes,
                    price_per_hour: None,
                }
            }));
        }
        Ok(seen)
    }
}

/// Whether a rule about one thing gives a right to everybody.
fn names_everybody(policy: &Value) -> bool {
    let bindings = policy["bindings"].as_array().into_iter().flatten();
    let mut members = bindings.flat_map(|one| one["members"].as_array().into_iter().flatten());
    members.any(|one| one.as_str().is_some_and(|one| EVERYBODY.contains(&one)))
}

const fn listing_right(kind: KeptKind) -> &'static str {
    match kind {
        KeptKind::Image => "compute.images.list",
        KeptKind::Snapshot => "compute.snapshots.list",
    }
}

const fn reading_right(kind: KeptKind) -> &'static str {
    match kind {
        KeptKind::Image => "compute.images.get",
        KeptKind::Snapshot => "compute.snapshots.get",
    }
}

#[async_trait]
impl Images for GoogleCloud {
    /// The server goes on running, so what its programs had not written yet is not in it. Google wants to hear
    /// that this is meant. It is kept in one region, because a copy over several costs more.
    async fn keep(&self, server: &str, kind: KeptKind, label: &Label) -> Result<Kept, Failure> {
        let id = Id::read(server)?;
        let found = self.caller.server(id).await?;
        let Some(disk) = found.as_ref().and_then(|server| server.own_disk()) else {
            let why = format!("The server {} is not there, or it has no disk", id.name);
            return Err(Failure::new(FailureKind::Unsupported, why));
        };
        let region = crate::server::region_of(id.zone);
        let project = self.caller.login.project().await?;
        let name = labels::google_name(&label.tag);
        let body = json!({
            "name": name,
            "description": label.name,
            "sourceDisk": format!("projects/{project}/zones/{}/disks/{disk}", id.zone),
            "storageLocations": [region],
            "labels": labels::kept(label),
        });
        let (list, right, force) = match kind {
            KeptKind::Image => ("images", "compute.images.create", "&forceCreate=true"),
            KeptKind::Snapshot => ("snapshots", "compute.snapshots.create", ""),
        };
        let request = request_id(&format!("anyrig/keep/{list}/{}", label.tag));
        let path = format!("projects/{project}/global/{list}?requestId={request}{force}");
        let made = self
            .caller
            .change("POST", &path, right, &body, Again::SameTwice);
        let made = made.await?;
        if let Some(mut refused) = crate::call::refused::failed(right, project, &made) {
            // What Google gave up can stay there, and it bills.
            return match self.caller.kept_of(kind, label).await {
                Ok(Some(left)) => Ok(left.kept(kind, project, region, None)),
                Ok(None) => Err(refused.into()),
                Err(_) => {
                    refused.failure.kind = FailureKind::NoAnswer;
                    Err(refused.into())
                }
            };
        }
        // Making it takes minutes. It bills from now on, so its ID goes back at once.
        let number = made["targetId"].as_str().filter(|number| is_number(number));
        let number = number.ok_or_else(|| unreadable(right, "it names no number"))?;
        Ok(Kept {
            kind,
            id: format!("{project}/{}/{name}/{number}", word_of(kind)),
            name: Some(label.name.clone()),
            region: region.to_owned(),
            tag: Some(label.tag.clone()),
            made_at: made["insertTime"].as_str().and_then(|at| at.parse().ok()),
            bytes: None,
            is_ready: false,
            has_failed: false,
            is_public: None,
            parts: Vec::new(),
        })
    }

    async fn kept(&self, region: &str) -> Result<Vec<Kept>, Failure> {
        let project = self.caller.login.project().await?;
        let mut all = Vec::new();
        for kind in [KeptKind::Image, KeptKind::Snapshot] {
            let found = self.caller.found(kind).await?.into_iter();
            for one in found.filter(|one| one.is_in(region)) {
                let is_public = self.caller.is_open(kind, &one).await?;
                all.push(one.kept(kind, project, region, is_public));
            }
        }
        Ok(all)
    }

    /// Google deletes these only by their names, so the number is compared first.
    async fn delete_kept(&self, id: &str, _parts: &[String]) -> Result<(), Failure> {
        let id = KeptId::read(id)?;
        if self.caller.kept_one(id).await?.is_none() {
            return Ok(());
        }
        let right = match id.kind {
            KeptKind::Image => "compute.images.delete",
            KeptKind::Snapshot => "compute.snapshots.delete",
        };
        let deleted = self
            .caller
            .change("DELETE", &id.path(), right, &Value::Null, Again::SameTwice)
            .await;
        match deleted {
            Ok(operation) => {
                self.caller.done("global", operation, right).await?;
                Ok(())
            }
            Err(no) if no.is_missing() => Ok(()),
            Err(no) => Err(no.into()),
        }
    }

    async fn kept_is_gone(
        &self,
        id: &str,
        _parts: &[String],
        since: Timestamp,
    ) -> Result<bool, Failure> {
        let id = KeptId::read(id)?;
        if self.caller.kept_one(id).await?.is_some() {
            return Ok(false);
        }
        let now = self.caller.google_time().await?;
        Ok(now.is_some_and(|now| now.duration_since(since) > HIDES))
    }

    /// The higher one of an image and a snapshot, because the question does not say which.
    async fn kept_price(&self, region: &str) -> Result<Usd, Failure> {
        let prices = self.prices(region).await?;
        let price = prices.image.zip(prices.snapshot);
        let price = price.and_then(|(image, snapshot)| micros(image.max(snapshot)));
        price.ok_or_else(|| {
            let why = format!(
                "Google's price list has no single price for an image and a snapshot in {region}"
            );
            Failure::new(FailureKind::Unsupported, why)
        })
    }
}

/// An amount of the price list in dollars, rounded up.
pub(crate) fn micros(parts: u64) -> Option<Usd> {
    Some(Usd::from_micros(parts.div_ceil(1_000_000)))
}
