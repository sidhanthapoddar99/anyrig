//! What the fake cloud holds, and what others do in it.

use std::collections::BTreeMap;

use anyrig_provider_contract::{Failure, FailureKind, Machine, Order};
use anyrig_types::{id::RecordId, money::Usd};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{
    DISK_PRICE, Held, Limits, Operation, Trouble, doors::Door, trouble::lost_answer, types,
};

mod others;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Server {
    id: String,
    account_id: String,
    tag: Option<RecordId>,
    /// False when somebody else started it.
    ours: bool,
    pending: bool,
    name: String,
    disks: Vec<String>,
    started_at: Timestamp,
    visible_at: Timestamp,
    end: Option<Timestamp>,
    gone_at: Option<Timestamp>,
    /// When its own disk was deleted, which can be after the server ended.
    disk_gone_at: Option<Timestamp>,
    /// Where it answers ssh.
    door: Option<Door>,
    #[serde(default)]
    server_type: String,
    #[serde(default)]
    project: Option<String>,
    /// The end that its start asked for.
    #[serde(default)]
    planned_end: Option<Timestamp>,
}

impl Server {
    fn machine(&self) -> Machine {
        Machine {
            id: self.id.clone(),
            tag: self.tag.clone(),
            pending: self.pending,
            // The disk it was started with. Others were attached later.
            parts: self.disks.first().cloned().into_iter().collect(),
            started_at: Some(self.started_at),
            price_per_hour: None,
        }
    }

    fn shut(&self) {
        if let Some(door) = &self.door {
            door.shut();
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Cloud {
    pub(crate) now: Timestamp,
    pub(crate) account_id: String,
    pub(crate) troubles: Vec<(Operation, Trouble)>,
    pub(crate) starts: usize,
    /// An hour costs twice as much as before.
    pub(crate) is_dearer: bool,
    /// After its own end a server leaves its disk, which goes on billing.
    pub(crate) disks_stay: bool,
    next: u32,
    servers: Vec<Server>,
    disks: Vec<String>,
    hanging: Vec<(String, Vec<String>)>,
    /// Every door that somebody answers. A server takes a free one.
    pub(crate) doors: Vec<Door>,
    /// It cannot give a server its keys.
    #[serde(default)]
    pub(crate) takes_no_keys: bool,
    /// Its servers end themselves, and it only ends what turns itself off.
    #[serde(default)]
    pub(crate) has_timers_inside: bool,
    /// How the IDs of servers and disks begin, where they look like those of a real cloud.
    #[serde(default)]
    pub(crate) ids: Option<(String, String)>,
    /// It rents more than the one type.
    #[serde(default)]
    pub(crate) rents_more: bool,
    /// It says "too many requests" to every call of this number, and to none at 0.
    #[serde(default)]
    pub(crate) crowd: usize,
    /// How often it was asked for what, once a test wants to know.
    #[serde(default)]
    pub(crate) calls: Option<BTreeMap<Operation, usize>>,
    /// Whoever asks whether one of these servers is gone never hears a word.
    #[serde(default)]
    pub(crate) quiet: Vec<String>,
    /// Which ends it holds, where it does not hold every one.
    #[serde(default)]
    pub(crate) limits: Option<Limits>,
    /// It says what a disk that stays costs in an hour.
    #[serde(default)]
    pub(crate) tells_after_end: bool,
}

impl Cloud {
    pub(crate) fn new() -> Self {
        Self {
            now: "2026-01-01T00:00:00Z".parse().expect("a time"),
            account_id: "account-1".to_owned(),
            troubles: Vec::new(),
            starts: 0,
            is_dearer: false,
            disks_stay: false,
            next: 0,
            servers: Vec::new(),
            disks: Vec::new(),
            hanging: Vec::new(),
            doors: Vec::new(),
            takes_no_keys: false,
            has_timers_inside: false,
            ids: None,
            rents_more: false,
            crowd: 0,
            calls: None,
            quiet: Vec::new(),
            limits: None,
            tells_after_end: false,
        }
    }

    /// Takes the trouble waiting for `on`. A trouble that stops the call is returned as its error.
    pub(crate) fn trouble(&mut self, on: Operation) -> Result<Option<Trouble>, Failure> {
        if let Some(calls) = &mut self.calls {
            *calls.entry(on).or_default() += 1;
            let all: usize = calls.values().sum();
            if self.crowd > 0 && all.is_multiple_of(self.crowd) {
                return Trouble::TooManyRequests.refusal().map_or(Ok(None), Err);
            }
        }
        let Some(index) = self
            .troubles
            .iter()
            .position(|(operation, _)| *operation == on)
        else {
            return Ok(None);
        };
        let (_, trouble) = self.troubles.remove(index);
        trouble.refusal().map_or(Ok(Some(trouble)), Err)
    }

    fn new_id(&mut self, kind: &str) -> String {
        self.next += 1;
        match &self.ids {
            Some((server, _)) if kind == "server" => format!("{server}{:017x}", self.next),
            Some((_, disk)) => format!("{disk}{:017x}", self.next),
            None => format!("{kind}-{}", self.next),
        }
    }

    fn new_disk(&mut self) -> String {
        let disk = self.new_id("disk");
        self.disks.push(disk.clone());
        disk
    }

    pub(crate) fn start(
        &mut self,
        order: &Order,
        trouble: Option<Trouble>,
    ) -> Result<Machine, Failure> {
        let end = match &self.limits {
            Some(limits) => limits.first(self.now, order.end)?,
            None => order.end,
        };
        self.starts += 1;
        let (id, disk) = (self.new_id("server"), self.new_disk());
        let late = match trouble {
            Some(Trouble::ShowsUpLate { minutes }) => SignedDuration::from_mins(minutes.into()),
            _ => SignedDuration::ZERO,
        };
        let door = (trouble != Some(Trouble::NoAddress)).then(|| self.free_door());
        if let Some(Some(door)) = &door {
            door.open(&order.boot, trouble);
        }
        let server = Server {
            id,
            account_id: self.account_id.clone(),
            tag: Some(order.tag.clone()),
            ours: true,
            pending: true,
            name: order.name.clone(),
            disks: vec![disk],
            started_at: self.now,
            visible_at: self.now + late,
            end: (trouble != Some(Trouble::NoTimer)).then_some(end),
            gone_at: None,
            disk_gone_at: None,
            door: door.flatten(),
            server_type: order.server_type.clone(),
            project: order.project.clone(),
            planned_end: Some(order.end),
        };
        let machine = server.machine();
        self.servers.push(server);
        if let Some(Trouble::TakenBack { minutes }) = trouble {
            self.now += SignedDuration::from_mins(minutes.into());
            self.end(&machine.id, &machine.parts, None);
            let why = "fake: the server ran, and it was taken back";
            return Err(Failure::new(FailureKind::NoCapacity, why).after_it_ran());
        }
        Ok(machine)
    }

    /// The servers of the open account that run and can be seen now.
    fn visible(&self) -> impl Iterator<Item = &Server> {
        self.servers.iter().filter(|s| {
            s.gone_at.is_none() && s.visible_at <= self.now && s.account_id == self.account_id
        })
    }

    pub(crate) fn find(&self, tag: &RecordId) -> Vec<Machine> {
        self.visible()
            .filter(|s| s.tag.as_ref() == Some(tag))
            .map(Server::machine)
            .collect()
    }

    pub(crate) fn look(&self, id: &str) -> Option<Machine> {
        self.visible().find(|s| s.id == id).map(Server::machine)
    }

    pub(crate) fn held(&self) -> Vec<Held> {
        let can_be_seen = |s: &&Server| s.visible_at <= self.now && s.account_id == self.account_id;
        let held = |server: &Server| {
            let is_there = |disk: &&String| self.disks.contains(disk);
            let door = server.door.as_ref().filter(|_| server.gone_at.is_none());
            Held {
                id: server.id.clone(),
                tag: server.tag.clone(),
                pending: server.pending,
                name: server.name.clone(),
                disks: server.disks.iter().filter(is_there).cloned().collect(),
                started_at: server.started_at,
                gone_at: server.gone_at,
                server_type: server.server_type.clone(),
                project: server.project.clone(),
                planned_end: server.planned_end,
                is_ending: self.hanging.iter().any(|(id, _)| *id == server.id),
                address: door.map(Door::address),
            }
        };
        self.servers.iter().filter(can_be_seen).map(held).collect()
    }

    pub(crate) fn next_failure(
        &mut self,
        on: Operation,
        which: fn(Trouble) -> bool,
    ) -> Option<Failure> {
        let next = self.troubles.iter().position(|(one, _)| *one == on)?;
        let (_, trouble) = self.troubles[next];
        which(trouble).then(|| {
            self.troubles.remove(next);
            trouble.refusal().unwrap_or_else(lost_answer)
        })
    }

    fn free_door(&self) -> Option<Door> {
        let is_taken = |door: &Door| {
            let mut open = self.servers.iter().filter(|s| s.gone_at.is_none());
            open.any(|s| s.door.as_ref() == Some(door))
        };
        let door = self.doors.iter().find(|door| !is_taken(door)).cloned();
        assert!(
            door.is_some() || self.doors.is_empty(),
            "more servers than doors"
        );
        door
    }

    pub(crate) fn door_of(&self, id: &str) -> Option<Door> {
        self.visible().find(|s| s.id == id)?.door.clone()
    }

    pub(crate) fn end_of(&self, id: &str) -> Option<Timestamp> {
        self.visible().find(|s| s.id == id).and_then(|s| s.end)
    }

    fn running(&mut self, id: &str) -> Option<&mut Server> {
        let account = self.account_id.clone();
        self.servers
            .iter_mut()
            .find(|s| s.id == id && s.gone_at.is_none() && s.account_id == account)
    }

    pub(crate) fn move_end(&mut self, id: &str, end: Timestamp) -> Result<(), Failure> {
        let (now, limits) = (self.now, self.limits);
        if let Some(server) = self.running(id) {
            server.end = Some(match (limits, server.end) {
                (Some(limits), Some(old)) => limits.later(now, old, end)?,
                _ => end,
            });
        }
        Ok(())
    }

    pub(crate) fn break_timer(&mut self, id: &str) {
        let server = self.running(id).expect("the server runs");
        server.end = None;
        if let Some(door) = &server.door {
            door.inside().stop_timers();
        }
    }

    /// Whether it ends this server once it is off, with these disks.
    pub(crate) fn ends_when_off(&self, id: &str, disks: &[String]) -> bool {
        let server = self.visible().find(|s| s.id == id);
        !self.disks_stay && server.is_some_and(|s| s.disks.first().into_iter().eq(disks))
    }

    fn door_inside(&mut self, id: &str) -> Door {
        let server = self.running(id).expect("the server runs");
        server.door.clone().expect("somebody answers for it")
    }

    pub(crate) fn reboot(&mut self, id: &str) {
        self.door_inside(id).inside().reboot();
    }

    pub(crate) fn refuse_next_move(&mut self, id: &str) {
        if self.has_timers_inside {
            self.door_inside(id).inside().set_fuse("fails", 0);
        } else {
            self.troubles
                .push((Operation::MoveEnd, Trouble::NotAllowed));
        }
    }

    pub(crate) fn cut_next_script(&mut self, id: &str, calls: u32) {
        self.door_inside(id).inside().set_fuse("dies", calls);
    }

    pub(crate) fn set_clock_off(&mut self, id: &str, by: SignedDuration) {
        let door = self.door_inside(id);
        door.inside().set_clock_off(by.as_secs());
    }

    /// Looks into each server for when it turns itself off. One that nobody answers for keeps the end that it
    /// was started with.
    fn read_timers(&mut self) {
        let now = self.now;
        for server in self.servers.iter_mut().filter(|s| s.gone_at.is_none()) {
            if let Some(door) = &server.door {
                let inside = door.inside();
                server.end = if inside.is_off() {
                    Some(now)
                } else {
                    inside.end()
                };
            }
        }
    }

    /// It leaves its disk where a server that ends by itself leaves it too.
    pub(crate) fn end_in_console(&mut self, id: &str) {
        let now = self.now;
        let server = self.running(id).expect("the server runs");
        server.end = Some(now);
        // What its timer says matters no more.
        if let Some(door) = server.door.take() {
            door.shut();
        }
        self.settle();
    }

    pub(crate) fn take_tag(&mut self, id: &str) {
        self.running(id).expect("the server runs").tag = None;
    }

    pub(crate) fn mark_proved(&mut self, id: &str) {
        if let Some(server) = self.running(id) {
            server.pending = false;
        }
    }

    pub(crate) fn end(&mut self, id: &str, disks: &[String], trouble: Option<Trouble>) {
        if trouble == Some(Trouble::Hangs) {
            self.hanging.push((id.to_owned(), disks.to_vec()));
            return;
        }
        let now = self.now;
        if let Some(server) = self.running(id) {
            server.gone_at = Some(now);
            server.shut();
        }
        for server in &mut self.servers {
            if server
                .disks
                .first()
                .is_some_and(|disk| disks.contains(disk))
            {
                server.disk_gone_at.get_or_insert(now);
            }
        }
        self.disks.retain(|disk| !disks.contains(disk));
    }

    pub(crate) fn finish_deletions(&mut self) {
        for (id, disks) in std::mem::take(&mut self.hanging) {
            self.end(&id, &disks, None);
        }
    }

    pub(crate) fn is_gone(&mut self, id: &str, disks: &[String]) -> bool {
        self.running(id).is_none() && !self.disks.iter().any(|disk| disks.contains(disk))
    }

    /// Ends every server whose own time has come, with the disk it was started with unless disks stay.
    pub(crate) fn settle(&mut self) {
        if self.has_timers_inside {
            self.read_timers();
        }
        let mut disks = Vec::new();
        for server in &mut self.servers {
            if server.gone_at.is_none()
                && let Some(end) = server.end.filter(|end| *end <= self.now)
            {
                server.gone_at = Some(end);
                server.shut();
                if !self.disks_stay {
                    server.disk_gone_at = Some(end);
                    disks.extend(server.disks.first().cloned());
                }
            }
        }
        self.disks.retain(|disk| !disks.contains(disk));
    }

    pub(crate) fn replace(&mut self, id: &str) -> String {
        let old = self.running(id).expect("the server runs").clone();
        self.end(id, &old.disks, None);
        self.by_somebody_else(old.name.clone(), &old)
    }

    pub(crate) fn copy_tag(&mut self, id: &str) -> String {
        let old = self.running(id).expect("the server runs").clone();
        self.by_somebody_else("other".to_owned(), &old)
    }

    pub(crate) fn add_disk(&mut self, id: &str) -> String {
        let disk = self.new_disk();
        self.running(id)
            .expect("the server runs")
            .disks
            .push(disk.clone());
        disk
    }

    pub(crate) fn left(&self) -> Vec<crate::Left> {
        self.servers
            .iter()
            .filter(|s| s.ours && s.gone_at.is_none())
            .map(|s| crate::Left {
                id: s.id.clone(),
                tag: s.tag.clone(),
                end: s.end,
            })
            .collect()
    }

    pub(crate) fn disks(&self) -> Vec<String> {
        self.disks.clone()
    }

    /// What the servers cost that anyrig started, all of them or those of one project.
    pub(crate) fn bill(&self, project: Option<&str>) -> Usd {
        let is_meant = |s: &&Server| project.is_none() || s.project.as_deref() == project;
        self.servers
            .iter()
            .filter(|s| s.ours)
            .filter(is_meant)
            .fold(Usd::ZERO, |sum, server| {
                let ended = server.gone_at.unwrap_or(self.now);
                let cleared = server.disk_gone_at.unwrap_or(self.now).max(ended);
                let price = types::price(&server.server_type);
                let hours = price.per_hour_for(ended.duration_since(server.started_at));
                let after = DISK_PRICE.per_hour_for(cleared.duration_since(ended));
                [hours, after].into_iter().fold(sum, |sum, cost| {
                    sum.checked_add(cost.expect("a small sum"))
                        .expect("a small sum")
                })
            })
    }
}
