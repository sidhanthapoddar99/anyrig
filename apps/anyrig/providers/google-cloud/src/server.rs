//! What an ID holds, and a server and a disk as Google describes them.

pub(crate) mod body;
pub(crate) mod boot;
pub(crate) mod end;
pub(crate) mod gone;
pub(crate) mod image;
pub(crate) mod labels;
pub(crate) mod may_start;
pub(crate) mod proof;
pub(crate) mod start;

use std::collections::BTreeMap;

use anyrig_provider_contract::{Failure, FailureKind, Machine};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::Value;

use crate::call::{
    Caller,
    refused::{Refused, unreadable},
    words::{is_name, is_number, is_project, last},
};

/// A server or a disk: `<project>/<zone>/<name>/<number>`. Google never uses the number twice. The name is
/// there for the person who looks for it in Google's console.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Id<'a> {
    pub(crate) project: &'a str,
    pub(crate) zone: &'a str,
    pub(crate) name: &'a str,
    pub(crate) number: &'a str,
}

impl<'a> Id<'a> {
    pub(crate) fn read(text: &'a str) -> Result<Self, Failure> {
        let parts: Vec<&str> = text.split('/').collect();
        let id = match parts.as_slice() {
            [project, zone, name, number] => Some(Self {
                project,
                zone,
                name,
                number,
            }),
            _ => None,
        };
        // Each part goes into an address, so none may change where that leads.
        let id = id.filter(|id| {
            is_project(id.project) && is_name(id.zone) && is_name(id.name) && is_number(id.number)
        });
        id.ok_or_else(|| {
            let why = format!("{text:?} is no server or disk of Google Cloud");
            Failure::new(FailureKind::Unsupported, why)
        })
    }

    /// `instances` or `disks`, by the number, so that a new one of the same name is never meant.
    pub(crate) fn path(&self, what: &str) -> String {
        format!(
            "projects/{}/zones/{}/{what}/{}",
            self.project, self.zone, self.number
        )
    }
}

/// The region that a zone is in: `europe-west3` for `europe-west3-a`.
pub(crate) fn region_of(zone: &str) -> &str {
    zone.rsplit_once('-').map_or(zone, |(region, _)| region)
}

/// It has no `Debug`, because the server's first key stands in its metadata.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Instance {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) status: String,
    pub(crate) zone: String,
    pub(crate) machine_type: String,
    pub(crate) creation_timestamp: Timestamp,
    pub(crate) last_start_timestamp: Option<Timestamp>,
    #[serde(default)]
    pub(crate) labels: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) label_fingerprint: String,
    #[serde(default)]
    pub(crate) metadata: Metadata,
    #[serde(default)]
    pub(crate) disks: Vec<Attached>,
    #[serde(default)]
    pub(crate) network_interfaces: Vec<Network>,
    #[serde(default)]
    pub(crate) scheduling: Scheduling,
    #[serde(default)]
    pub(crate) resource_status: ResourceStatus,
    #[serde(default)]
    pub(crate) deletion_protection: bool,
}

#[derive(Default, Deserialize)]
pub(crate) struct Metadata {
    #[serde(default)]
    pub(crate) items: Vec<Item>,
}

#[derive(Deserialize)]
pub(crate) struct Item {
    pub(crate) key: String,
    pub(crate) value: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Attached {
    /// The address of the disk, by its name.
    pub(crate) source: Option<String>,
    #[serde(default)]
    pub(crate) boot: bool,
    #[serde(default)]
    pub(crate) auto_delete: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Network {
    #[serde(default)]
    pub(crate) access_configs: Vec<Access>,
}

#[derive(Deserialize)]
pub(crate) struct Access {
    #[serde(rename = "natIP")]
    pub(crate) address: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Scheduling {
    pub(crate) provisioning_model: Option<String>,
    pub(crate) instance_termination_action: Option<String>,
    pub(crate) termination_time: Option<Timestamp>,
    pub(crate) max_run_duration: Option<Value>,
}

#[derive(Default, Deserialize)]
pub(crate) struct ResourceStatus {
    #[serde(default)]
    pub(crate) scheduling: Running,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Running {
    pub(crate) termination_timestamp: Option<Timestamp>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Disk {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) zone: Option<String>,
    pub(crate) status: Option<String>,
    pub(crate) creation_timestamp: Timestamp,
    #[serde(default)]
    pub(crate) labels: BTreeMap<String, String>,
    /// The servers that hold it.
    #[serde(default)]
    pub(crate) users: Vec<String>,
    /// Google writes this number as a text.
    pub(crate) size_gb: Option<String>,
}

impl Disk {
    pub(crate) fn id(&self, project: &str, zone: &str) -> String {
        format!("{project}/{zone}/{}/{}", self.name, self.id)
    }
}

impl Instance {
    pub(crate) fn zone(&self) -> &str {
        last(&self.zone)
    }

    pub(crate) fn id(&self, project: &str) -> String {
        format!("{project}/{}/{}/{}", self.zone(), self.name, self.id)
    }

    pub(crate) fn machine(&self, project: &str, disk: Option<String>) -> Machine {
        Machine {
            id: self.id(project),
            tag: labels::tag(&self.labels),
            pending: labels::is_pending(&self.labels),
            parts: disk.into_iter().collect(),
            started_at: Some(self.creation_timestamp),
            // Google never says what one server costs.
            price_per_hour: None,
        }
    }

    /// The name of its boot disk. A disk that somebody attached later is none of its parts.
    pub(crate) fn own_disk(&self) -> Option<&str> {
        let disk = self.disks.iter().find(|disk| disk.boot)?;
        Some(last(disk.source.as_deref()?))
    }
}

impl Caller {
    /// The server with exactly this number. A stopped one counts as there, because its disk bills and its end is
    /// no longer set.
    pub(crate) async fn server(&self, id: Id<'_>) -> Result<Option<Instance>, Refused> {
        self.own(id).await?;
        let right = "compute.instances.get";
        let found: Option<Instance> = self.read_one(&id.path("instances"), right).await?;
        if found.as_ref().is_some_and(|found| found.id != id.number) {
            return Err(unreadable(right, "it is about another server"));
        }
        Ok(found)
    }

    pub(crate) async fn disk(&self, id: Id<'_>) -> Result<Option<Disk>, Refused> {
        self.own(id).await?;
        let right = "compute.disks.get";
        let found: Option<Disk> = self.read_one(&id.path("disks"), right).await?;
        if found.as_ref().is_some_and(|found| found.id != id.number) {
            return Err(unreadable(right, "it is about another disk"));
        }
        Ok(found)
    }

    /// The disk that has this name right now.
    pub(crate) async fn disk_named(&self, zone: &str, name: &str) -> Result<Option<Disk>, Refused> {
        let project = self.login.project().await?;
        let path = format!("projects/{project}/zones/{zone}/disks/{name}");
        self.read_one(&path, "compute.disks.get").await
    }

    /// A login of another project cannot say anything about this ID.
    pub(crate) async fn own(&self, id: Id<'_>) -> Result<(), Failure> {
        let project = self.login.project().await?;
        if id.project == project {
            return Ok(());
        }
        let why = format!(
            "{} is in the project {}, and the configuration {} opens {project}",
            id.name, id.project, self.login.profile
        );
        Err(Failure::new(FailureKind::NotAllowed, why)
            .with_fix("Use the account of that project, or set the configuration back to it"))
    }

    /// Those of these servers that are there, each with its disk, out of one list of each.
    pub(crate) async fn machines(&self, ids: &[Id<'_>]) -> Result<Vec<Machine>, Refused> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let project = self.login.project().await?;
        let (servers, disks) = tokio::try_join!(
            self.everywhere::<Instance>("instances", None, "compute.instances.list"),
            self.everywhere::<Disk>("disks", None, "compute.disks.list"),
        )?;
        let is_asked = |server: &&Instance| ids.iter().any(|id| id.number == server.id);
        let servers = servers.iter().map(|(_, server)| server).filter(is_asked);
        let disk_of = |server: &Instance| {
            let name = server.own_disk()?;
            let mut there = disks.iter().filter(|(zone, _)| zone == server.zone());
            let (zone, disk) = there.find(|(_, disk)| disk.name == name)?;
            Some(disk.id(project, zone))
        };
        Ok(servers
            .map(|server| server.machine(project, disk_of(server)))
            .collect())
    }

    /// The server as anyrig knows one, with the number of its own disk. Without that disk nobody could say
    /// later that all of it is gone, so a server whose disk does not show has no parts and no proof.
    pub(crate) async fn machine(&self, server: &Instance) -> Result<Machine, Refused> {
        let project = self.login.project().await?;
        let mut disk = None;
        if let Some(name) = server.own_disk().filter(|name| is_name(name)) {
            let found = self.disk_named(server.zone(), name).await?;
            disk = found.map(|disk| disk.id(project, server.zone()));
        }
        Ok(server.machine(project, disk))
    }
}
