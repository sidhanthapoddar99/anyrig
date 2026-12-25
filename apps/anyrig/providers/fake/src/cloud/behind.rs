//! What goes on in the servers that somebody answers for, and what a test does to it.

use jiff::SignedDuration;

use super::Cloud;
use crate::{Operation, Trouble, doors::Door};

impl Cloud {
    /// How many servers of this type the open account runs.
    pub(crate) fn running_of(&self, server_type: &str) -> u64 {
        let its = |s: &&super::Server| s.server_type == server_type;
        self.visible().filter(its).count() as u64
    }

    pub(crate) fn take_tag(&mut self, id: &str) {
        self.running(id).expect("the server runs").tag = None;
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

    /// The server stands still from now on, or runs again.
    pub(crate) fn pause(&mut self, id: &str, is_stopped: bool) {
        self.running(id).expect("the server is there").is_stopped = is_stopped;
        let door = self.door_inside(id);
        if is_stopped {
            door.pause();
        } else {
            door.go_on();
        }
    }

    pub(crate) fn door_inside(&mut self, id: &str) -> Door {
        let server = self.running(id).expect("the server runs");
        server.door.clone().expect("somebody answers for it")
    }

    pub(crate) fn reboot(&mut self, id: &str) {
        self.door_inside(id).inside().reboot();
    }

    pub(crate) fn refuse_next_move(&mut self, id: &str) {
        if self.has_timers_inside || self.market.is_some() {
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
    pub(super) fn read_timers(&mut self) {
        let now = self.now;
        for server in self.servers.iter_mut().filter(|s| s.gone_at.is_none()) {
            if let Some(door) = &server.door {
                let inside = door.inside();
                server.end = if inside.is_off() {
                    Some(now)
                } else if inside.is_container() {
                    inside.called_end()
                } else {
                    inside.end()
                };
            }
        }
    }
}
