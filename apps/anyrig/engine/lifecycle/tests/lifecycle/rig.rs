//! A throwaway home with the fake provider beside it.

use std::{collections::BTreeMap, path::Path};

use anyrig_base::{clock::Clock, home::Home, node::Node};
use anyrig_fake::{Fake, REGION, TYPE};
use anyrig_lifecycle::{Lifecycle, Outcome, Recovered, Request};
use anyrig_store::Store;
use anyrig_types::{
    id::{NodeId, RecordId},
    money::Usd,
    record::{Body, Record},
    server::{Capacity, Server, ServerState},
};
use jiff::{SignedDuration, Timestamp};

pub(crate) const HOURS: i64 = 4;

pub(crate) struct Rig {
    pub(crate) home: Home,
    pub(crate) store: Store,
    pub(crate) fake: Fake,
    node: NodeId,
    /// Removed with everything in it at the end. Empty in a child, whose parent owns the folder.
    dir: Option<tempfile::TempDir>,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let mut rig = Self::at(&dir.path().join("home"));
        rig.dir = Some(dir);
        rig
    }

    /// The rig in a home that exists already, as the next command finds it.
    pub(crate) fn at(root: &Path) -> Self {
        let home = Home::at(root).expect("a home");
        let node = Node::load(&home).expect("a node").id;
        let store = Store::open(&home).expect("a database");
        let fake = Fake::at(home.root());
        Self {
            home,
            store,
            fake,
            node,
            dir: None,
        }
    }

    /// The folder around the home.
    pub(crate) fn folder(&self) -> &Path {
        self.dir.as_ref().expect("only a child has none").path()
    }

    pub(crate) fn life(&self) -> Lifecycle<'_> {
        Lifecycle {
            home: &self.home,
            store: &self.store,
            node: &self.node,
            clock: &self.fake,
            provider: &self.fake,
        }
    }

    pub(crate) fn records(&self) -> Vec<Record> {
        self.store
            .list(false)
            .expect("read")
            .all_sound()
            .expect("all sound")
    }

    pub(crate) fn server(&self, id: &RecordId) -> Server {
        self.records()
            .iter()
            .find(|r| r.id == *id)
            .and_then(Record::server)
            .expect("a server")
            .clone()
    }

    /// The one server this rig ever asked for.
    pub(crate) fn only_server(&self) -> RecordId {
        let servers: Vec<_> = self
            .records()
            .into_iter()
            .filter(|r| r.server().is_some())
            .collect();
        assert_eq!(servers.len(), 1);
        servers[0].id.clone()
    }

    pub(crate) fn end_time(&self, hours: i64) -> Timestamp {
        self.fake.now() + SignedDuration::from_hours(hours)
    }

    pub(crate) async fn recover(&self) -> Vec<Outcome> {
        let recovered = self.life().recover().await.expect("recovery runs");
        recovered
            .into_iter()
            .map(|Recovered { outcome, .. }| outcome)
            .collect()
    }

    /// What the end of every test must look like: nothing runs, no disk is left, every record is closed,
    /// and the records hold no less than the bill.
    pub(crate) fn assert_settled(&self) {
        assert_eq!(self.fake.left(), [], "a server still runs");
        assert_eq!(
            self.fake.disks(),
            Vec::<String>::new(),
            "a disk still bills"
        );
        assert!(
            self.spent() >= self.fake.bill(),
            "{} was written down, and {} billed",
            self.spent(),
            self.fake.bill()
        );
        for record in self.records() {
            assert!(!record.is_open(), "{record:?} is still open");
        }
    }

    pub(crate) fn spent(&self) -> Usd {
        self.records()
            .iter()
            .fold(Usd::ZERO, |sum, record| match &record.body {
                Body::Reservation(r) => sum
                    .checked_add(r.spent.unwrap_or(r.amount))
                    .expect("a small sum"),
                _ => sum,
            })
    }

    /// Every server that runs is known by a record or carries a record's tag, and has an end of its own
    /// that its reservation reaches.
    pub(crate) fn assert_nothing_lost(&self) {
        let records = self.records();
        for left in self.fake.left() {
            let record = records
                .iter()
                .find(|r| Some(&r.id) == left.tag.as_ref())
                .unwrap_or_else(|| panic!("no record and no tag finds {left:?}"));
            let server = record.server().expect("a server");
            assert_ne!(
                server.state,
                ServerState::Gone,
                "{left:?} runs and its record is closed"
            );
            assert!(
                left.end.is_some_and(|end| end <= server.reserved_end),
                "{left:?} outlives its money"
            );
        }
    }
}

impl Drop for Rig {
    /// No test may leave a server running, whether it looked or not.
    fn drop(&mut self) {
        if self.dir.is_some() && !std::thread::panicking() {
            assert_eq!(self.fake.left(), [], "the test left a server running");
        }
    }
}

pub(crate) fn request() -> Request {
    Request {
        name: "trial".to_owned(),
        description: "a test".to_owned(),
        project: None,
        labels: BTreeMap::from([("kind".to_owned(), "test".to_owned())]),
        profile: "test".to_owned(),
        server_type: TYPE.to_owned(),
        region: REGION.to_owned(),
        capacity: Capacity::OnDemand,
        time: SignedDuration::from_hours(HOURS),
        max_usd: None,
    }
}
