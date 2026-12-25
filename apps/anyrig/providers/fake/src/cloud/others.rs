//! What somebody else starts in the fake cloud, and all that stands in it.

use anyrig_provider_contract::{Seen, Thing};
use anyrig_types::id::RecordId;

use super::{Cloud, Server};
use crate::DISK_PRICE;

impl Cloud {
    /// Whoever copies all tags of a server copies the pending mark with them.
    pub(super) fn by_somebody_else(&mut self, name: String, old: &Server) -> String {
        let (id, disk) = (self.new_id("server"), self.new_disk());
        self.servers.push(Server {
            id: id.clone(),
            account_id: self.account_id.clone(),
            tag: old.tag.clone(),
            ours: false,
            pending: old.pending,
            name,
            disks: vec![disk],
            started_at: self.now,
            visible_at: self.now,
            end: None,
            gone_at: None,
            disk_gone_at: None,
            door: None,
            server_type: old.server_type.clone(),
            project: old.project.clone(),
            planned_end: old.planned_end,
            is_linked: false,
            is_stopped: false,
        });
        id
    }

    /// A server that no anyrig on this computer asked for. With a tag another computer's did.
    pub(crate) fn start_by_other(&mut self, name: &str, tag: Option<RecordId>) -> String {
        let (id, disk) = (self.new_id("server"), self.new_disk());
        self.servers.push(Server {
            id: id.clone(),
            account_id: self.account_id.clone(),
            tag,
            ours: false,
            pending: false,
            name: name.to_owned(),
            disks: vec![disk],
            started_at: self.now,
            visible_at: self.now,
            end: None,
            gone_at: None,
            disk_gone_at: None,
            door: None,
            server_type: "db.large".to_owned(),
            project: None,
            planned_end: None,
            is_linked: false,
            is_stopped: false,
        });
        id
    }

    pub(crate) fn keep_snapshot(&mut self, bytes: u64) -> String {
        let id = self.new_id("snapshot");
        self.purse.snapshots.push((id.clone(), bytes));
        id
    }

    /// The servers that run, the disks that no server holds, and the snapshots.
    pub(crate) fn everything(&self) -> Vec<Seen> {
        let servers = self.visible().map(|server| Seen {
            thing: Thing::Server,
            id: server.id.clone(),
            tag: server.tag.clone(),
            pending: server.pending,
            name: Some(server.name.clone()),
            project: server.project.clone(),
            server_type: Some(server.server_type.clone()),
            state: if server.is_stopped {
                "stopped"
            } else {
                "running"
            }
            .to_owned(),
            started_at: Some(server.started_at),
            planned_end: server.planned_end,
            bytes: None,
            price_per_hour: None,
        });
        let is_held = |disk: &String| {
            let mut open = self.servers.iter().filter(|s| s.gone_at.is_none());
            open.any(|s| s.disks.contains(disk))
        };
        let disks = self.disks.iter().filter(|disk| !is_held(disk));
        let disks = disks.map(|disk| {
            // It keeps the tags that its server got.
            let mut servers = self.servers.iter();
            let its = servers.find(|s| s.disks.first() == Some(disk));
            Seen {
                thing: Thing::Disk,
                id: disk.clone(),
                tag: its.and_then(|its| its.tag.clone()),
                pending: false,
                name: its.map(|its| its.name.clone()),
                project: its.and_then(|its| its.project.clone()),
                server_type: None,
                state: "available".to_owned(),
                started_at: its.map(|its| its.started_at),
                planned_end: its.and_then(|its| its.planned_end),
                bytes: None,
                price_per_hour: Some(DISK_PRICE),
            }
        });
        let snapshots = self.purse.snapshots.iter().map(|(id, bytes)| Seen {
            thing: Thing::Snapshot,
            id: id.clone(),
            tag: None,
            pending: false,
            name: None,
            project: None,
            server_type: None,
            state: "kept".to_owned(),
            started_at: None,
            planned_end: None,
            bytes: Some(*bytes),
            price_per_hour: None,
        });
        servers.chain(disks).chain(snapshots).collect()
    }
}
