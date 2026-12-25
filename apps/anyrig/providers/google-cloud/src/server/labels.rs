//! The labels and the metadata by which anyrig finds its own things again, and everything that costs money on a
//! project. A label takes only small letters, so a person's texts stand in the metadata.

use std::collections::BTreeMap;

use anyrig_provider_contract::{Label, Seen, Thing};
use anyrig_types::{id::RecordId, server::Capacity};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    call::{Caller, refused::Refused, words::last},
    server::{Disk, Instance, region_of},
    zones::shows_in,
};

/// The record's ID, on everything that anyrig makes.
pub(crate) const SERVER: &str = "anyrig-server";
pub(crate) const STATE: &str = "anyrig-state";
pub(crate) const PENDING: &str = "pending";
pub(crate) const PROVED: &str = "proved";
/// Whether Spot was asked for, so that the proof can compare it with what Google made of it.
pub(crate) const CAPACITY: &str = "anyrig-capacity";
/// Seconds since 1970, because a label takes no colon.
pub(crate) const END: &str = "anyrig-planned-end";
/// The day on which anyrig asks to delete what is kept. Nothing deletes it by itself.
const UNTIL: &str = "anyrig-until";
/// In the metadata.
pub(crate) const NAME: &str = "anyrig-name";
pub(crate) const PROJECT: &str = "anyrig-project";

const GIB: u64 = 1 << 30;

pub(crate) type Labels = BTreeMap<String, String>;

pub(crate) fn tag(labels: &Labels) -> Option<RecordId> {
    labels.get(SERVER)?.parse().ok()
}

/// The word for [`CAPACITY`].
pub(crate) const fn word_of(capacity: Capacity) -> &'static str {
    match capacity {
        Capacity::OnDemand => "on-demand",
        Capacity::Spot => "spot",
    }
}

/// Only the one word says so. A server whose label somebody changed is not ended because its start died.
pub(crate) fn is_pending(labels: &Labels) -> bool {
    labels.get(STATE).is_some_and(|state| state == PENDING)
}

/// The labels of a snapshot, an image or a bucket.
pub(crate) fn kept(label: &Label) -> Value {
    let mut labels = json!({ SERVER: label.tag.as_str() });
    if let Some(until) = label.until {
        labels[UNTIL] = json!(until.as_second().to_string());
    }
    labels
}

/// The name that Google gets for what belongs to this record. It has to be new in its zone or its project and
/// takes only small letters, so the person's own name goes elsewhere.
pub(crate) fn google_name(tag: &RecordId) -> String {
    let letters = tag.as_str().rsplit('_').next().unwrap_or_default();
    format!("anyrig-{letters}")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reserved {
    id: String,
    name: String,
    status: Option<String>,
    address_type: Option<String>,
    creation_timestamp: Option<Timestamp>,
    #[serde(default)]
    labels: Labels,
}

impl Caller {
    /// Everything in this region that can cost money, whoever made it. One list goes over all zones, because
    /// Google counts questions.
    pub(crate) async fn everything(&self, region: &str) -> Result<Vec<Seen>, Refused> {
        let project = self.login.project().await?;
        let (servers, disks, addresses, kept, buckets) = tokio::try_join!(
            self.everywhere::<Instance>("instances", None, "compute.instances.list"),
            self.everywhere::<Disk>("disks", None, "compute.disks.list"),
            self.everywhere::<Reserved>("addresses", None, "compute.addresses.list"),
            self.all_kept(region),
            self.all_buckets(),
        )?;
        let here = |zone: &str| region_of(zone) == region;
        let mut seen: Vec<Seen> = Vec::new();
        let servers = servers.iter().filter(|(zone, _)| here(zone));
        seen.extend(servers.map(|(_, server)| server.seen(project)));
        // A disk that a server holds goes with that server, or it shows up here once it is loose. A disk over
        // two zones stands under its region.
        let loose = disks
            .iter()
            .filter(|(place, disk)| (here(place) || place == region) && disk.users.is_empty());
        seen.extend(loose.map(|(place, disk)| disk.seen(project, place)));
        let addresses = addresses.iter().filter(|(place, address)| {
            shows_in(place, region) && address.address_type.as_deref() != Some("INTERNAL")
        });
        seen.extend(addresses.map(|(place, address)| Seen {
            thing: Thing::Address,
            id: format!("{project}/{place}/{}/{}", address.name, address.id),
            tag: tag(&address.labels),
            pending: false,
            name: Some(address.name.clone()),
            project: None,
            server_type: None,
            state: small(address.status.as_deref()),
            started_at: address.creation_timestamp,
            planned_end: None,
            bytes: None,
            price_per_hour: None,
        }));
        seen.extend(kept);
        let buckets = buckets
            .into_iter()
            .filter(|bucket| shows_in(&bucket.region, region));
        seen.extend(buckets.map(|bucket| Seen {
            thing: Thing::Bucket,
            id: bucket.id,
            tag: bucket.tag,
            pending: false,
            name: Some(bucket.name),
            project: None,
            server_type: None,
            // Whether anybody can read it is what a person wants to know of a bucket.
            state: if bucket.is_public == Some(false) {
                "closed to the public".to_owned()
            } else {
                "may be open to the public".to_owned()
            },
            started_at: bucket.made_at,
            planned_end: None,
            bytes: None,
            price_per_hour: None,
        }));
        Ok(seen)
    }
}

/// Google's own word in small letters.
pub(crate) fn small(state: Option<&str>) -> String {
    state.unwrap_or("not said").to_ascii_lowercase()
}

fn planned_end(labels: &Labels) -> Option<Timestamp> {
    Timestamp::from_second(labels.get(END)?.parse().ok()?).ok()
}

impl Instance {
    fn text(&self, key: &str) -> Option<String> {
        let item = self.metadata.items.iter().find(|item| item.key == key)?;
        item.value.clone().filter(|value| !value.is_empty())
    }

    fn seen(&self, project: &str) -> Seen {
        Seen {
            thing: Thing::Server,
            id: self.id(project),
            tag: tag(&self.labels),
            pending: is_pending(&self.labels),
            name: self.text(NAME).or_else(|| Some(self.name.clone())),
            project: self.text(PROJECT),
            server_type: Some(last(&self.machine_type).to_owned()),
            state: small(Some(&self.status)),
            started_at: Some(self.last_start_timestamp.unwrap_or(self.creation_timestamp)),
            planned_end: planned_end(&self.labels),
            bytes: None,
            price_per_hour: None,
        }
    }
}

impl Disk {
    fn seen(&self, project: &str, place: &str) -> Seen {
        let gib = self
            .size_gb
            .as_ref()
            .and_then(|size| size.parse::<u64>().ok());
        let place = self.zone.as_deref().map_or(place, last);
        Seen {
            thing: Thing::Disk,
            id: self.id(project, place),
            tag: tag(&self.labels),
            pending: is_pending(&self.labels),
            name: Some(self.name.clone()),
            project: None,
            server_type: None,
            state: small(self.status.as_deref()),
            started_at: Some(self.creation_timestamp),
            planned_end: planned_end(&self.labels),
            bytes: gib.and_then(|gib| gib.checked_mul(GIB)),
            price_per_hour: None,
        }
    }
}
