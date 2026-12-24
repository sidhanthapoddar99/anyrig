//! What the fake cloud holds, and what others do in it.

use anyrig_provider_contract::{Failure, FailureKind, Machine, Order};
use anyrig_types::{id::RecordId, money::Usd};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{DISK_PRICE, PRICE, doors::Door};

/// The calls that can run into trouble.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    Account,
    Offers,
    Start,
    Find,
    Look,
    Address,
    ProveEnd,
    MoveEnd,
    MarkProved,
    End,
    IsGone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trouble {
    /// It happens, and the answer is lost.
    LostAnswer,
    /// A start happens, its answer is lost, and nobody can see the server for this many minutes.
    ShowsUpLate {
        minutes: u32,
    },
    /// A start happens without the timer that ends the server.
    NoTimer,
    /// A start happens, and the server answers ssh with a host key that nobody gave it.
    AnotherHostKey,
    /// A start happens, and the server takes every connection and never says a word.
    Silent,
    /// A start happens, and the server never gets an address.
    NoAddress,
    /// An end is accepted and never finishes, until the test says so.
    Hangs,
    /// The provider says no, and nothing happens.
    TooManyRequests,
    QuotaFull,
    NoCapacity,
    LoginExpired,
    NoLogin,
    NotAllowed,
    /// The network is down, and nothing happens.
    Offline,
}

impl Trouble {
    /// The error of a call that did nothing.
    fn refusal(self) -> Option<Failure> {
        let (kind, message) = match self {
            Self::LostAnswer
            | Self::ShowsUpLate { .. }
            | Self::NoTimer
            | Self::AnotherHostKey
            | Self::Silent
            | Self::NoAddress
            | Self::Hangs => {
                return None;
            }
            Self::TooManyRequests => (FailureKind::RateLimited, "fake: too many requests"),
            Self::QuotaFull => (FailureKind::QuotaFull, "fake: the quota is full"),
            Self::NoCapacity => (
                FailureKind::NoCapacity,
                "fake: no server of that type is free",
            ),
            Self::LoginExpired => (FailureKind::LoginExpired, "fake: the login has expired"),
            Self::NoLogin => (FailureKind::NoLogin, "fake: there is no login"),
            Self::NotAllowed => (FailureKind::NotAllowed, "fake: the account may not do that"),
            Self::Offline => (
                FailureKind::Unreachable,
                "fake: the provider cannot be reached",
            ),
        };
        Some(Failure::new(kind, message))
    }

    pub(crate) fn loses_answer(self) -> bool {
        matches!(self, Self::LostAnswer | Self::ShowsUpLate { .. })
    }
}

pub(crate) fn lost_answer() -> Failure {
    Failure::new(
        FailureKind::NoAnswer,
        "fake: the connection broke before the answer",
    )
}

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
}

impl Server {
    fn machine(&self) -> Machine {
        Machine {
            id: self.id.clone(),
            tag: self.tag.clone(),
            pending: self.pending,
            // The disk it was started with. Others were attached later.
            parts: self.disks.first().cloned().into_iter().collect(),
            started_at: self.started_at,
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
        }
    }

    /// Takes the trouble waiting for `on`. A trouble that stops the call is returned as its error.
    pub(crate) fn trouble(&mut self, on: Operation) -> Result<Option<Trouble>, Failure> {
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
        format!("{kind}-{}", self.next)
    }

    fn new_disk(&mut self) -> String {
        let disk = self.new_id("disk");
        self.disks.push(disk.clone());
        disk
    }

    pub(crate) fn start(&mut self, order: &Order, trouble: Option<Trouble>) -> Machine {
        self.starts += 1;
        let (id, disk) = (self.new_id("server"), self.new_disk());
        let late = match trouble {
            Some(Trouble::ShowsUpLate { minutes }) => SignedDuration::from_mins(minutes.into()),
            _ => SignedDuration::ZERO,
        };
        let door = (trouble != Some(Trouble::NoAddress)).then(|| self.free_door());
        if let Some(Some(door)) = &door {
            door.open(&order.keys, trouble);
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
            end: (trouble != Some(Trouble::NoTimer)).then_some(order.end),
            gone_at: None,
            disk_gone_at: None,
            door: door.flatten(),
        };
        let machine = server.machine();
        self.servers.push(server);
        machine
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

    pub(crate) fn move_end(&mut self, id: &str, end: Timestamp) {
        if let Some(server) = self.running(id) {
            server.end = Some(end);
        }
    }

    pub(crate) fn break_timer(&mut self, id: &str) {
        self.running(id).expect("the server runs").end = None;
    }

    /// It leaves its disk where a server that ends by itself leaves it too.
    pub(crate) fn end_in_console(&mut self, id: &str) {
        let now = self.now;
        self.running(id).expect("the server runs").end = Some(now);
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

    /// Whoever copies all tags of a server copies the pending mark with them.
    fn by_somebody_else(&mut self, name: String, old: &Server) -> String {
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
        });
        id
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

    pub(crate) fn bill(&self) -> Usd {
        self.servers
            .iter()
            .filter(|s| s.ours)
            .fold(Usd::ZERO, |sum, server| {
                let ended = server.gone_at.unwrap_or(self.now);
                let cleared = server.disk_gone_at.unwrap_or(self.now).max(ended);
                let hours = PRICE.per_hour_for(ended.duration_since(server.started_at));
                let after = DISK_PRICE.per_hour_for(cleared.duration_since(ended));
                [hours, after].into_iter().fold(sum, |sum, cost| {
                    sum.checked_add(cost.expect("a small sum"))
                        .expect("a small sum")
                })
            })
    }
}
