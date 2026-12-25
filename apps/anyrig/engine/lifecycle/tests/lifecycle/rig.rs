//! A throwaway home with the fake provider beside it.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use anyrig_access::{LIMITS, Limits};
use anyrig_base::{clock::Clock, files, home::Home, node::Node};
use anyrig_config::{Config, Place};
use anyrig_fake::{Doors, Fake, NAME, REGION, TYPE};
use anyrig_inventory::{
    Inventory, Program,
    view::{ProviderView, ServiceView, Snapshot},
};
use anyrig_lifecycle::{Lifecycle, Look, Outcome, PATIENCE, Recovered, Request};
use anyrig_provider_contract::Provider;
use anyrig_store::Store;
use anyrig_types::{
    id::{NodeId, RecordId},
    money::Usd,
    record::{Body, Record},
    server::{Capacity, Server, ServerState},
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

use crate::cloud;

pub(crate) const HOURS: i64 = 4;

/// The account that every request names. A test that is about caps sets its own in front of it.
pub(crate) const ACCOUNT: &str = "[accounts.test]\nprovider = \"fake\"\nprofile = \"test\"\n";
/// The most servers that run at once in a test.
const DOORS: usize = 6;
/// Far above what any other test spends.
const NO_MATTER: &str = "[caps]\nday = 1000\n";

pub(crate) struct Rig {
    pub(crate) home: Home,
    pub(crate) store: Store,
    pub(crate) fake: Fake,
    pub(crate) node: NodeId,
    config: Config,
    pub(crate) zone: TimeZone,
    pub(crate) limits: Limits,
    /// Answers ssh for the servers. The parent of a child does it for that one too.
    pub(crate) doors: Option<Doors>,
    pub(crate) provider: Box<dyn Provider>,
    /// Answers for the cloud, also for a child of this rig.
    pub(crate) cloud: Option<cloud::Open>,
    /// Removed with everything in it at the end. Empty in a child, whose parent owns the folder.
    dir: Option<tempfile::TempDir>,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let root = dir.path().join("home");
        let home = Home::at(&root).expect("a home");
        let open = cloud::open(&Fake::at(home.root()), home.root());
        let mut rig = Self::at(&root);
        rig.cloud = Some(open);
        rig.dir = Some(dir);
        rig.doors = Some(rig.fake.answer_ssh(DOORS));
        rig.configure(&format!("{NO_MATTER}{ACCOUNT}"));
        rig
    }

    /// A rig with these caps. They are what stands in the file, in front of the one account or behind it.
    pub(crate) fn with_caps(before: &str, behind: &str) -> Self {
        let mut rig = Self::new();
        rig.configure(&format!("{before}{ACCOUNT}{behind}"));
        rig
    }

    /// Writes the config, for this rig and for every one that is opened in this home later.
    pub(crate) fn configure(&mut self, text: &str) {
        files::write_private(&self.home.config(), text.as_bytes()).expect("written");
        self.config = config_of(&self.home);
    }

    /// Writes the project file, for this rig and for every one that is opened in this home later.
    pub(crate) fn in_project(&mut self, text: &str) {
        let folder = project_folder(self.home.root());
        std::fs::create_dir_all(&folder).expect("made");
        std::fs::write(folder.join("anyrig.toml"), text).expect("written");
        self.config = config_of(&self.home);
    }

    /// What every screen shows now.
    pub(crate) fn snapshot(&self) -> Snapshot {
        let program = Program {
            version: "1.2.3".to_owned(),
            providers: vec![ProviderView {
                name: NAME.to_owned(),
                title: "Fake".to_owned(),
                built: true,
                tried: true,
            }],
            newer: |_| None,
            service: |_| ServiceView::default(),
            notices: &[],
        };
        let clock = Box::new(self.fake.clone());
        Inventory::new(self.home.clone(), program, clock, self.zone.clone())
            .in_project(Place::at(project_folder(self.home.root()), None))
            .read()
            .expect("a snapshot")
    }

    /// The rig in a home that exists already, as the next command finds it.
    pub(crate) fn at(root: &Path) -> Self {
        let home = Home::at(root).expect("a home");
        let node = Node::load(&home).expect("a node").id;
        let store = Store::open(&home).expect("a database");
        let fake = Fake::at(home.root());
        let config = config_of(&home);
        Self {
            home,
            store,
            provider: cloud::provider(&fake, root),
            fake,
            node,
            config,
            zone: TimeZone::UTC,
            limits: LIMITS,
            doors: None,
            cloud: None,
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
            config: &self.config,
            zone: &self.zone,
            clock: &self.fake,
            provider: &*self.provider,
            patience: PATIENCE,
            limits: self.limits,
            progress: &|_| {},
        }
    }

    /// Starts a server where nothing may stop it, and gives its ID.
    pub(crate) async fn start(&self, request: &Request) -> RecordId {
        let started = self.life().start(request).await.expect("it starts");
        assert!(!started.is_reused, "nobody asked for it before");
        started.record.id
    }

    pub(crate) fn records(&self) -> Vec<Record> {
        let records = self.store.list(false).expect("read");
        assert_eq!(records.damaged, [], "all sound");
        records.sound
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
        let look = Look {
            answer: std::time::Duration::from_secs(30),
            without: &[],
        };
        self.recover_within(look).await
    }

    pub(crate) async fn recover_within(&self, look: Look<'_>) -> Vec<Outcome> {
        let recovered = self.life().recover(look).await.expect("recovery runs");
        recovered
            .into_iter()
            .map(|Recovered { outcome, .. }| outcome)
            .collect()
    }

    /// What the end of every test must look like: nothing runs, no disk is left, every record is closed,
    /// no proof is left, and the records hold no less than the bill.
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
        assert_eq!(self.home.proofs().expect("read"), [], "a proof is left");
        assert_eq!(self.keys_left(), 0, "a key is left");
    }

    /// How many servers have a folder with keys.
    pub(crate) fn keys_left(&self) -> usize {
        let folder = self.home.root().join("keys");
        std::fs::read_dir(folder).expect("read").count()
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

/// Beside the home, as the folder of a project is.
fn project_folder(home: &Path) -> PathBuf {
    home.with_file_name("project")
}

fn config_of(home: &Home) -> Config {
    let place = Place::at(project_folder(home.root()), None);
    Config::read(&home.config(), &[NAME])
        .and_then(|config| config.in_project(Some(&place), &[NAME]))
        .expect("a config")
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
        traffic_out_gib: None,
        max_usd: None,
        key: None,
        job: None,
        room: None,
        from: None,
        shared: None,
        most_per_hour: None,
        place: None,
        sends: None,
    }
}
