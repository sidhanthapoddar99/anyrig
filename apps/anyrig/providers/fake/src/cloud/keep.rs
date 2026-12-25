//! What the fake cloud keeps without a server: buckets, snapshots, images and container images.

use std::{iter, path::Path};

use anyrig_provider_contract::{
    Bucket, Failure, FailureKind, Kept, KeptKind, Label, Line, LineKind, Part, Seen, Thing,
};
use anyrig_types::{id::RecordId, money::Usd};
use jiff::{SignedDuration, Timestamp, ToSpan, civil::Date};
use serde::{Deserialize, Serialize};

use super::{
    Cloud,
    ages::Age,
    bill::midnight,
    files::{File, Pieces},
};
use crate::{KEPT_PRICE, REGION, Trouble, disk};

/// The disk of each of its servers.
pub(crate) const DISK_BYTES: u64 = 8 << 30;
const GIB: u64 = 1 << 30;
/// The hours of a month of 31 days. A real provider bills by the real month, so what anyrig counts is never less.
const MONTH_HOURS: u128 = 31 * 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Kind {
    Bucket,
    Snapshot,
    Image,
}

/// One thing that is kept. An image has a snapshot below it, which bills and has an ID of its own.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Stored {
    pub(crate) id: String,
    pub(super) kind: Kind,
    account_id: String,
    tag: Option<RecordId>,
    ours: bool,
    name: String,
    project: Option<String>,
    made_at: Timestamp,
    visible_at: Timestamp,
    ready_at: Timestamp,
    /// The cloud has given up making it.
    #[serde(default)]
    has_failed: bool,
    /// The size of a disk. That of a bucket is the sum of its files.
    disk_bytes: u64,
    parts: Vec<String>,
    pub(super) is_public: bool,
    is_hanging: bool,
    gone_at: Option<Timestamp>,
    pub(crate) files: Vec<File>,
    pub(super) pieces: Vec<Pieces>,
    /// How many GiB it had until each moment at which its size changed.
    sizes: Vec<(Timestamp, u64)>,
    /// The rules by which the cloud deletes its files.
    pub(super) ages: Vec<Age>,
}

fn priced(weight: u128) -> u64 {
    let micros = u128::from(KEPT_PRICE.micros()) * weight / (MONTH_HOURS * 3600);
    u64::try_from(micros).expect("a small sum")
}

pub(super) fn no_such(what: &str) -> Failure {
    Failure::new(FailureKind::NotAllowed, format!("fake: there is no {what}"))
}

impl Stored {
    fn bytes(&self) -> u64 {
        match self.kind {
            Kind::Bucket => {
                let files: u64 = self.files.iter().map(|file| file.bytes).sum();
                let pieces = self.pieces.iter().flat_map(|copy| &copy.all);
                files + pieces.map(|(_, bytes, _)| bytes).sum::<u64>()
            }
            Kind::Snapshot | Kind::Image => self.disk_bytes,
        }
    }

    /// Notes the size that it had until now, before that changes.
    pub(super) fn weigh(&mut self, now: Timestamp) {
        self.sizes.push((now, self.bytes().div_ceil(GIB)));
    }

    /// What it had cost by this moment, in GiB times seconds.
    fn weight(&self, moment: Timestamp) -> u128 {
        let end = self.gone_at.unwrap_or(Timestamp::MAX).min(moment);
        let last = (Timestamp::MAX, self.bytes().div_ceil(GIB));
        let mut from = self.made_at;
        let mut all = 0;
        for (until, gib) in self.sizes.iter().chain([&last]) {
            let to = (*until).min(end).max(from);
            let seconds = to.duration_since(from).as_secs().max(0).unsigned_abs();
            all += u128::from(*gib) * u128::from(seconds);
            from = to;
        }
        all
    }

    /// The same in millionths of a dollar. Such sums for the days next to each other add up to the whole.
    fn cost(&self, moment: Timestamp) -> u64 {
        priced(self.weight(moment))
    }

    fn kept(&self, now: Timestamp) -> Option<Kept> {
        let kind = match self.kind {
            Kind::Bucket => return None,
            Kind::Snapshot => KeptKind::Snapshot,
            Kind::Image => KeptKind::Image,
        };
        let is_ready = self.is_ready(now);
        Some(Kept {
            kind,
            id: self.id.clone(),
            name: Some(self.name.clone()),
            region: REGION.to_owned(),
            tag: self.tag.clone(),
            made_at: Some(self.made_at),
            bytes: is_ready.then_some(self.disk_bytes),
            is_ready,
            has_failed: self.has_failed,
            is_public: Some(self.is_public),
            parts: self.parts.clone(),
        })
    }

    fn is_ready(&self, now: Timestamp) -> bool {
        self.ready_at <= now && !self.has_failed
    }

    fn bucket(&self) -> Option<Bucket> {
        (self.kind == Kind::Bucket).then(|| Bucket {
            id: self.id.clone(),
            name: self.name.clone(),
            region: REGION.to_owned(),
            tag: self.tag.clone(),
            made_at: Some(self.made_at),
            is_public: Some(self.is_public),
        })
    }
}

impl Cloud {
    /// The size of a server's disk, and so of a copy of it.
    pub(crate) fn disk_bytes(&self) -> u64 {
        self.kept_gib.map_or(DISK_BYTES, |gib| u64::from(gib) * GIB)
    }

    fn store(&mut self, kind: Kind, label: &Label, trouble: Option<Trouble>) -> usize {
        let id = self.new_id(match kind {
            Kind::Bucket => "bucket",
            Kind::Snapshot => "snapshot",
            Kind::Image => "image",
        });
        let late = match trouble {
            Some(Trouble::ShowsUpLate { minutes }) => SignedDuration::from_mins(minutes.into()),
            _ => SignedDuration::ZERO,
        };
        let work = match trouble {
            Some(Trouble::ReadyLate { minutes }) => SignedDuration::from_mins(minutes.into()),
            _ => SignedDuration::ZERO,
        };
        let parts = if kind == Kind::Image {
            vec![self.new_id("snapshot")]
        } else {
            Vec::new()
        };
        self.stored.push(Stored {
            id,
            kind,
            account_id: self.account_id.clone(),
            tag: Some(label.tag.clone()),
            ours: true,
            name: label.name.clone(),
            project: label.project.clone(),
            made_at: self.now,
            visible_at: self.now + late,
            ready_at: self.now + work,
            has_failed: trouble == Some(Trouble::GivesUp),
            disk_bytes: match kind {
                Kind::Bucket => 0,
                Kind::Snapshot | Kind::Image => self.disk_bytes(),
            },
            parts,
            is_public: trouble == Some(Trouble::OpenToAll),
            is_hanging: false,
            gone_at: None,
            files: Vec::new(),
            pieces: Vec::new(),
            sizes: Vec::new(),
            ages: Vec::new(),
        });
        self.stored.len() - 1
    }

    pub(super) fn stored(&self) -> impl Iterator<Item = &Stored> {
        self.stored.iter().filter(|one| {
            one.gone_at.is_none() && one.visible_at <= self.now && one.account_id == self.account_id
        })
    }

    pub(super) fn stored_any(&self, id: &str) -> Option<&Stored> {
        let mut all = self.stored.iter();
        all.find(|one| one.id == id && one.gone_at.is_none() && one.account_id == self.account_id)
    }

    pub(crate) fn stored_mut(&mut self, id: &str) -> Result<&mut Stored, Failure> {
        let account = self.account_id.clone();
        let mut all = self.stored.iter_mut();
        all.find(|one| one.id == id && one.gone_at.is_none() && one.account_id == account)
            .ok_or_else(|| no_such(id))
    }

    pub(crate) fn make_bucket(&mut self, label: &Label, trouble: Option<Trouble>) -> Bucket {
        let at = self.store(Kind::Bucket, label, trouble);
        self.stored[at].bucket().expect("a bucket")
    }

    pub(crate) fn buckets(&self) -> Vec<Bucket> {
        self.stored().filter_map(Stored::bucket).collect()
    }

    /// The disk of a server that runs, copied into the folder `cloud` beside this file.
    pub(crate) fn keep(
        &mut self,
        cloud: &Path,
        server: &str,
        kind: KeptKind,
        label: &Label,
        trouble: Option<Trouble>,
    ) -> Result<Kept, Failure> {
        if self.look(server).is_none() {
            return Err(no_such(server));
        }
        let kind = match kind {
            KeptKind::Snapshot => Kind::Snapshot,
            KeptKind::Image => Kind::Image,
        };
        let door = self.door_of(server);
        let at = self.store(kind, label, trouble);
        if let Some(door) = door {
            disk::copy(door.folder(), &disk::place(cloud, &self.stored[at].id));
        }
        Ok(self.stored[at].kept(self.now).expect("no bucket"))
    }

    pub(crate) fn kept(&self) -> Vec<Kept> {
        self.stored().filter_map(|one| one.kept(self.now)).collect()
    }

    /// Whether a server can start from it now.
    pub(crate) fn starts_from(&self, id: &str) -> bool {
        self.stored()
            .any(|one| one.id == id && one.kind != Kind::Bucket && one.is_ready(self.now))
    }

    /// The least disk for a server from it.
    pub(crate) fn needs_gib(&self, id: &str) -> u32 {
        let bytes = self.stored_any(id).map_or(0, |one| one.disk_bytes);
        u32::try_from(bytes.div_ceil(GIB)).unwrap_or(u32::MAX)
    }

    pub(crate) fn delete_stored(
        &mut self,
        id: &str,
        trouble: Option<Trouble>,
    ) -> Result<(), Failure> {
        let now = self.now;
        // Deleting what is gone succeeds.
        let Ok(one) = self.stored_mut(id) else {
            return Ok(());
        };
        if one.kind == Kind::Bucket && !one.files.is_empty() {
            return Err(Failure::new(
                FailureKind::NotAllowed,
                "fake: the bucket is not empty",
            ));
        }
        if trouble == Some(Trouble::Hangs) {
            one.is_hanging = true;
            return Ok(());
        }
        one.gone_at = Some(now);
        Ok(())
    }

    pub(crate) fn finish_kept_deletions(&mut self) {
        let now = self.now;
        for one in self.stored.iter_mut().filter(|one| one.is_hanging) {
            one.is_hanging = false;
            one.gone_at = Some(now);
        }
    }

    /// Every one that is not gone, seen or not, because the cloud itself knows.
    pub(crate) fn stored_is_gone(&self, id: &str) -> bool {
        let mut all = self.stored.iter();
        !all.any(|one| one.id == id && one.gone_at.is_none())
    }

    /// The lists of the cloud do not show it any more, although it is there.
    pub(crate) fn hide_kept(&mut self, id: &str) {
        self.stored_mut(id).expect("it is there").visible_at = Timestamp::MAX;
    }

    /// Somebody makes a snapshot of their own and copies the tag of this one onto it.
    pub(crate) fn copy_kept_tag(&mut self, id: &str) -> String {
        let old = self.stored_mut(id).expect("it is there").clone();
        let new = self.new_id("snapshot");
        self.stored.push(Stored {
            id: new.clone(),
            ours: false,
            made_at: self.now,
            visible_at: self.now,
            ready_at: self.now,
            ..old
        });
        new
    }

    /// Somebody makes a snapshot of this size in the cloud's own console.
    pub(crate) fn keep_snapshot(&mut self, bytes: u64) -> String {
        let id = self.new_id("snapshot");
        self.stored.push(Stored {
            id: id.clone(),
            kind: Kind::Snapshot,
            account_id: self.account_id.clone(),
            tag: None,
            ours: false,
            name: "by-hand".to_owned(),
            project: None,
            made_at: self.now,
            visible_at: self.now,
            ready_at: self.now,
            has_failed: false,
            disk_bytes: bytes,
            parts: Vec::new(),
            is_public: false,
            is_hanging: false,
            gone_at: None,
            files: Vec::new(),
            pieces: Vec::new(),
            sizes: Vec::new(),
            ages: Vec::new(),
        });
        id
    }

    pub(crate) fn kept_everything(&self) -> Vec<Seen> {
        let seen = |one: &Stored| Seen {
            thing: match one.kind {
                Kind::Bucket => Thing::Bucket,
                Kind::Snapshot => Thing::Snapshot,
                Kind::Image => Thing::Image,
            },
            id: one.id.clone(),
            tag: one.tag.clone(),
            pending: false,
            name: Some(one.name.clone()),
            project: one.project.clone(),
            server_type: None,
            state: if one.is_ready(self.now) {
                "ready"
            } else {
                "pending"
            }
            .to_owned(),
            started_at: Some(one.made_at),
            planned_end: None,
            bytes: Some(one.bytes()),
            price_per_hour: None,
        };
        // The list of snapshots has those that an image is made of too, with the same tag.
        let parts = |one: &Stored| {
            let part = |id: &String| Seen {
                thing: Thing::Snapshot,
                id: id.clone(),
                ..seen(one)
            };
            let parts: Vec<_> = one.parts.iter().map(part).collect();
            iter::once(seen(one)).chain(parts)
        };
        self.stored().flat_map(parts).collect()
    }

    /// What anyrig keeps and nobody has deleted.
    pub(crate) fn kept_left(&self) -> Vec<String> {
        let ours = self
            .stored
            .iter()
            .filter(|one| one.ours && one.gone_at.is_none());
        ours.map(|one| one.id.clone()).collect()
    }

    pub(crate) fn kept_bill(&self, project: Option<&str>) -> Usd {
        let ours = self.stored.iter().filter(|one| one.ours);
        let meant = ours.filter(|one| project.is_none() || one.project.as_deref() == project);
        Usd::from_micros(priced(meant.map(|one| one.weight(self.now)).sum()))
    }

    /// The lines of the bill for what is kept, by the day. An image bills by the snapshot below it.
    pub(super) fn kept_lines(&self, (from, to): (Date, Timestamp), lines: &mut Vec<Line>) {
        for one in &self.stored {
            if one.account_id != self.account_id {
                continue;
            }
            let (thing, what) = match one.kind {
                Kind::Bucket => (Thing::Bucket, "fake: files"),
                Kind::Snapshot | Kind::Image => (Thing::Snapshot, "fake: snapshot"),
            };
            let mut day = from;
            while midnight(day) < to {
                let next = day.checked_add(1.day()).expect("a day in the calendar");
                let micros = one.cost(midnight(next).min(to)) - one.cost(midnight(day));
                if micros > 0 {
                    lines.push(Line {
                        day,
                        what: what.to_owned(),
                        kind: LineKind::Use,
                        part: Part::Of(thing),
                        tag: one.tag.clone(),
                        amount: Usd::from_micros(micros),
                        thing: Some(one.parts.first().unwrap_or(&one.id).clone()),
                    });
                }
                day = next;
            }
        }
    }
}
