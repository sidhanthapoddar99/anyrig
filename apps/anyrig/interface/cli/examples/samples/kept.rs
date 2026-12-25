//! Buckets, snapshots and images: some that are ready, and one of each that is gone.

use std::collections::BTreeMap;

use anyrig_types::{
    cause::Refusal,
    kept::{Built, Kept, KeptState, Size, UseFor, What},
    money::Usd,
    record::Body,
};

use crate::{
    About, Samples,
    servers::{self, GENERAL},
};

const GIB: u64 = 1 << 30;
const DAY: i64 = 24 * 60;

struct Thing<'a> {
    what: What,
    name: &'a str,
    description: &'a str,
    project: &'a str,
    use_for: Option<UseFor>,
    /// In GiB, now and at the start. A bucket grows.
    size: (u64, u64),
    /// Dollars for a GiB and month.
    each: &'a str,
    /// Days from now.
    made: i64,
    delete_on: i64,
    gone: Option<i64>,
}

const THINGS: [Thing<'_>; 7] = [
    Thing {
        what: What::Bucket,
        name: "results",
        description: "What the training wrote",
        project: "atlas",
        use_for: Some(UseFor::Files),
        size: (212, 40),
        each: "0.023",
        made: -24,
        delete_on: 66,
        gone: None,
    },
    Thing {
        what: What::Bucket,
        name: "saves",
        description: "What long jobs put away while they run",
        project: "loom",
        use_for: Some(UseFor::Saves),
        size: (18, 6),
        each: "0.023",
        made: -9,
        delete_on: 21,
        gone: None,
    },
    Thing {
        what: What::Bucket,
        name: "old-results",
        description: "",
        project: "atlas",
        use_for: Some(UseFor::Files),
        size: (31, 31),
        each: "0.023",
        made: -40,
        delete_on: -12,
        gone: Some(-12),
    },
    Thing {
        what: What::Snapshot,
        name: "map-data",
        description: "The disk with the winter map",
        project: "atlas",
        use_for: None,
        size: (120, 120),
        each: "0.05",
        made: -11,
        delete_on: 19,
        gone: None,
    },
    Thing {
        what: What::Snapshot,
        name: "map-data-autumn",
        description: "",
        project: "atlas",
        use_for: None,
        size: (96, 96),
        each: "0.05",
        made: -38,
        delete_on: -8,
        gone: Some(-8),
    },
    Thing {
        what: What::Image,
        name: "rust-tools",
        description: "Compilers and tools, so that a test starts at once",
        project: "loom",
        use_for: None,
        size: (24, 24),
        each: "0.05",
        made: -6,
        delete_on: 54,
        gone: None,
    },
    Thing {
        what: What::Image,
        name: "rust-tools-old",
        description: "",
        project: "loom",
        use_for: None,
        size: (22, 22),
        each: "0.05",
        made: -36,
        delete_on: -6,
        gone: Some(-6),
    },
];

impl Samples<'_> {
    pub(super) fn kept(&mut self) -> Result<(), Refusal> {
        THINGS.iter().try_for_each(|thing| self.thing(thing))
    }

    fn thing(&mut self, thing: &Thing<'_>) -> Result<(), Refusal> {
        let account = servers::account_of(GENERAL);
        let size = |samples: &Self, day: i64, gib: u64| Size {
            at: samples.at(day * DAY + 30),
            bytes: gib * GIB,
        };
        let sizes = [
            size(self, thing.made, thing.size.1),
            size(self, thing.gone.unwrap_or(-1), thing.size.0),
        ];
        let is_disk = thing.what != What::Bucket;
        let built = Built {
            list_name: thing.name.to_owned(),
            recipe: "5a".repeat(32),
            is_tried: true,
            needs_try: true,
            setup_seconds: Some(412),
        };
        let kept = Kept {
            what: thing.what,
            state: if thing.gone.is_some() {
                KeptState::Gone
            } else {
                KeptState::Ready
            },
            provider_id: Some(format!("sample-{}-{}", thing.what.word(), thing.name)),
            parts: Vec::new(),
            region: "us-east-1".to_owned(),
            of: None,
            use_for: thing.use_for,
            delete_on: self.at(thing.delete_on * DAY),
            most_bytes: 2 * thing.size.0 * GIB,
            size: Some(sizes[1]),
            coming: 0,
            size_is_most: is_disk,
            per_gib_month: Usd::parse(thing.each).unwrap_or_default(),
            arch: is_disk.then(|| "x86_64".to_owned()),
            disk_gib: is_disk.then_some(200),
            built: (thing.what == What::Image).then_some(built),
            made_at: Some(self.at(thing.made * DAY)),
            gone_at: thing.gone.map(|day| self.at(day * DAY)),
            files_go: None,
        };
        let about = About {
            name: thing.name,
            description: thing.description,
            project: thing.project,
            account,
            labels: BTreeMap::new(),
            created: thing.made * DAY,
            changed: thing.gone.unwrap_or(-1) * DAY,
        };
        let id = self.put(about, Body::Kept(kept))?;
        sizes
            .into_iter()
            .try_for_each(|size| self.write.put_size(&id, size))
    }
}
