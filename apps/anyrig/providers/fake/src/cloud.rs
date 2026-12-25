//! What the fake cloud holds, and what others do in it.

use std::{collections::BTreeMap, path::Path};

use anyrig_provider_contract::{Failure, FailureKind, Machine, Order, WhyGone};
use anyrig_types::{id::RecordId, money::Usd, server::Capacity};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{
    Held, HeldEnds, Operation, Trouble, allowance::Allowance, disk, doors::Door, linked,
    trouble::lost_answer, types,
};

pub(crate) mod ages;
mod behind;
mod bill;
mod files;
mod keep;
mod market;
mod others;

pub(crate) use bill::Purse;
pub(crate) use files::Given;
pub(crate) use keep::{DISK_BYTES, Stored};
pub use market::Market;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Server {
    pub(crate) id: String,
    account_id: String,
    tag: Option<RecordId>,
    /// False when somebody else started it.
    ours: bool,
    pending: bool,
    name: String,
    disks: Vec<String>,
    started_at: Timestamp,
    visible_at: Timestamp,
    pub(crate) end: Option<Timestamp>,
    pub(crate) gone_at: Option<Timestamp>,
    /// When its own disk was deleted, which can be after the server ended.
    disk_gone_at: Option<Timestamp>,
    /// Where it answers ssh.
    door: Option<Door>,
    #[serde(default)]
    server_type: String,
    #[serde(default)]
    project: Option<String>,
    /// The end that its start asked for, or a later one that was noted since.
    #[serde(default)]
    planned_end: Option<Timestamp>,
    /// No ssh reaches it. Then its ID is made out of its tag, and nobody says when it started.
    #[serde(default)]
    pub(crate) is_linked: bool,
    /// It stands still, and its disk bills on.
    #[serde(default)]
    is_stopped: bool,
    /// What an hour of it costs as a Spot server. Nothing for one on demand.
    #[serde(default)]
    spot: Option<Usd>,
    /// What it asked for, or nothing for the usual one.
    #[serde(default)]
    disk_gib: Option<u32>,
}

impl Server {
    /// What an hour of it costs.
    fn price(&self) -> Usd {
        let its = || types::price_with(&self.server_type, self.disk_gib.unwrap_or_default());
        self.spot.unwrap_or_else(its)
    }

    fn machine(&self) -> Machine {
        Machine {
            id: self.id.clone(),
            tag: self.tag.clone(),
            pending: self.pending,
            // The disk it was started with. Others were attached later.
            parts: self.disks.first().cloned().into_iter().collect(),
            started_at: (!self.is_linked).then_some(self.started_at),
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
    /// It keeps a list of its own, which still has the prices from before they rose.
    pub(crate) has_an_old_list: bool,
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
    /// No ssh reaches its machines, and they are worked on over a link.
    #[serde(default)]
    pub(crate) is_linked: bool,
    /// Nobody says what its units are worth.
    #[serde(default)]
    pub(crate) hides_worth: bool,
    /// Nobody has signed in yet.
    #[serde(default)]
    pub(crate) asks_for_login: bool,
    /// What one account may have: at once, in an hour, in a day, and the longest in hours.
    #[serde(default)]
    pub(crate) allows: [Option<u32>; 4],
    /// A start that the cloud has not finished with.
    #[serde(default)]
    pub(crate) is_start_open: bool,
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
    pub(crate) held_ends: Option<HeldEnds>,
    /// It says what a disk that stays costs in an hour.
    #[serde(default)]
    pub(crate) tells_after_end: bool,
    /// It rents strangers' machines as containers.
    #[serde(default)]
    pub(crate) market: Option<Market>,
    /// How many calls and servers the account may have, and what it has paid for already.
    #[serde(default)]
    pub(crate) allowance: Allowance,
    /// What it keeps without a server, also what is gone by now.
    #[serde(default)]
    pub(crate) stored: Vec<Stored>,
    /// The addresses that open a file, and the port where somebody answers for them.
    #[serde(default)]
    pub(crate) given: Vec<Given>,
    #[serde(default)]
    pub(crate) links_at: Option<u16>,
    /// Its addresses take whatever comes, because it cannot hold one to a size and a hash.
    #[serde(default)]
    pub(crate) holds_none: bool,
    /// What is left of what it pays with, and what it was asked about that.
    #[serde(default)]
    pub(crate) purse: Purse,
    #[serde(default)]
    pub(crate) spot: Spot,
    /// It also has Spot prices, single hosts and a second region.
    #[serde(default)]
    pub(crate) is_wide: bool,
    /// The least that a start costs, and what a GiB to the internet does.
    #[serde(default)]
    pub(crate) beside: Option<(Usd, Usd)>,
    /// How large each disk is that is kept from now on.
    #[serde(default)]
    pub(crate) kept_gib: Option<u32>,
    /// It does not say how large the disk of a server is.
    #[serde(default)]
    pub(crate) hides_disks: bool,
}

/// What it does with servers that it may take back.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Spot {
    pub(crate) is_rented: bool,
    pub(crate) has_none_left: bool,
    /// The servers that it took back.
    pub(crate) taken: Vec<String>,
}

impl Cloud {
    pub(crate) fn new() -> Self {
        Self {
            now: "2026-01-01T00:00:00Z".parse().expect("a time"),
            account_id: "account-1".to_owned(),
            troubles: Vec::new(),
            starts: 0,
            is_dearer: false,
            has_an_old_list: false,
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
            is_linked: false,
            hides_worth: false,
            asks_for_login: false,
            allows: [None; 4],
            is_start_open: false,
            crowd: 0,
            calls: None,
            quiet: Vec::new(),
            held_ends: None,
            tells_after_end: false,
            market: None,
            allowance: Allowance::default(),
            stored: Vec::new(),
            given: Vec::new(),
            links_at: None,
            holds_none: false,
            purse: Purse::default(),
            spot: Spot::default(),
            is_wide: false,
            beside: None,
            kept_gib: None,
            hides_disks: false,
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

    /// `beside` is the folder that the cloud's file lies in.
    pub(crate) fn start(
        &mut self,
        order: &Order,
        beside: &Path,
        trouble: Option<Trouble>,
    ) -> Result<Machine, Failure> {
        let image = order.wishes.image.as_deref();
        if image.is_some_and(|image| !self.starts_from(image)) {
            return Err(Failure::new(
                FailureKind::NotAllowed,
                "fake: there is no such image that is ready",
            ));
        }
        let kept = image.map(|image| disk::place(beside, image));
        let disk_gib = order.wishes.disk_gib;
        let has = disk_gib.unwrap_or(types::USUAL_GIB);
        if image.is_some_and(|image| self.needs_gib(image) > has) {
            return Err(Failure::new(
                FailureKind::NotAllowed,
                "fake: that disk is smaller than the one that it starts from",
            ));
        }
        let price = types::price_with(&order.server_type, disk_gib.unwrap_or_default());
        let most = order.wishes.most_per_hour;
        if disk_gib.is_some() && most.is_some_and(|most| price > most) {
            return Err(Failure::new(
                FailureKind::NotAllowed,
                "fake: that disk costs more than was agreed to",
            ));
        }
        let end = match &self.held_ends {
            Some(limits) => limits.first(self.now, order.end)?,
            None => order.end,
        };
        self.starts += 1;
        let (mut id, disk) = (self.new_id("server"), self.new_disk());
        if self.is_linked {
            id = linked::id_of(&order.tag);
        }
        let late = match trouble {
            Some(Trouble::ShowsUpLate { minutes }) => SignedDuration::from_mins(minutes.into()),
            _ => SignedDuration::ZERO,
        };
        let has_door = trouble != Some(Trouble::NoAddress) && !self.is_linked;
        let door = has_door.then(|| self.free_door());
        if let Some(Some(door)) = &door {
            door.open(&order.boot, trouble, kept.as_deref());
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
            // On a linked one only a program inside knows the end.
            end: (trouble != Some(Trouble::NoTimer) && !self.is_linked).then_some(end),
            gone_at: None,
            disk_gone_at: None,
            door: door.flatten(),
            server_type: order.server_type.clone(),
            project: order.project.clone(),
            planned_end: Some(order.end),
            is_linked: self.is_linked,
            is_stopped: false,
            spot: (order.capacity == Capacity::Spot).then(|| crate::market::now(self, price)),
            disk_gib,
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

    pub(crate) fn disks_of_servers(&self) -> Vec<u32> {
        let ours = self.servers.iter().filter(|server| server.ours);
        ours.map(|server| server.disk_gib.unwrap_or(types::USUAL_GIB))
            .collect()
    }

    /// Every machine that no ssh reaches.
    pub(crate) fn linked(&mut self) -> impl Iterator<Item = &mut Server> {
        self.servers.iter_mut().filter(|server| server.is_linked)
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
        let mut running = self.visible().filter(|s| !s.is_stopped);
        running.find(|s| s.id == id).map(Server::machine)
    }

    /// One that it is quiet about is missing in the answer, as in a short answer of a real provider.
    pub(crate) fn look_many(&self, ids: &[String]) -> Vec<Machine> {
        self.visible()
            .filter(|s| ids.contains(&s.id) && !self.quiet.contains(&s.id))
            .map(Server::machine)
            .collect()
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
        let server = self.visible().find(|s| s.id == id && !s.is_stopped)?;
        server.door.clone()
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
        let (now, limits) = (self.now, self.held_ends);
        if let Some(server) = self.running(id) {
            server.end = Some(match (limits, server.end) {
                (Some(limits), Some(old)) => limits.later(now, old, end)?,
                _ => end,
            });
        }
        Ok(())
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

    /// The provider takes the server back. Its disk goes with it, unless disks stay. A market only pauses a rental, and
    /// its disk bills on.
    pub(crate) fn take_back(&mut self, id: &str) {
        if self.market.is_some() {
            self.pause(id, true);
        } else {
            self.end_in_console(id);
        }
        self.spot.taken.push(id.to_owned());
    }

    pub(crate) fn why_gone(&self, id: &str) -> WhyGone {
        if self.spot.taken.iter().any(|one| one == id) {
            return WhyGone::TakenBack;
        }
        let its = self.servers.iter().find(|server| server.id == id);
        if its.is_some_and(|server| server.gone_at.is_some()) {
            WhyGone::Ended
        } else {
            WhyGone::CannotTell(None)
        }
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
        if self.has_timers_inside || self.market.is_some() {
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
}
