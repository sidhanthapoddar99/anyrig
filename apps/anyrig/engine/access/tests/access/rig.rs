//! One server at the fake provider with its record, as a start leaves it.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyrig_access::{Access, Ends, Host, LIMITS, Limits, Ran, Reach, Wanted, boot};
use anyrig_base::{clock::Clock, home::Home, node::Node, random, stop::Asked};
use anyrig_fake::{Doors, Fake, Machines, NAME, Operation, PRICE, REGION, TYPE, Trouble};
use anyrig_provider_contract::{Keys, Order, Provider, link::Mark};
use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::NodeId,
    record::{Body, RECORD_VERSION, Record, Run},
    server::{Account, Capacity, Server, ServerState},
};
use jiff::SignedDuration;

/// Short, so that what never comes is given up within a test. A computer that runs many tests at once still
/// answers well within them.
const SHORT: Limits = Limits {
    connect: Duration::from_secs(3),
    answer: Duration::from_secs(1),
    stop: Duration::from_millis(400),
    lost: Duration::from_millis(1500),
    question: Duration::from_secs(3),
    ..LIMITS
};

pub(crate) struct Rig {
    /// Ends before the folder goes.
    pub(crate) doors: Doors,
    pub(crate) home: Home,
    pub(crate) store: Store,
    pub(crate) fake: Fake,
    pub(crate) node: NodeId,
    pub(crate) record: Record,
    pub(crate) limits: Limits,
    /// The key that opens the server.
    pub(crate) login: String,
    /// Without ssh. They stop before their folder goes.
    _machines: Option<Machines>,
    _dir: tempfile::TempDir,
}

/// Everything that was written into it so far.
#[derive(Clone, Default)]
pub(crate) struct Heard(Arc<Mutex<Vec<u8>>>);

impl Rig {
    pub(crate) async fn new() -> Self {
        Self::with(None).await
    }

    pub(crate) async fn with(trouble: Option<Trouble>) -> Self {
        Self::make(trouble, false).await
    }

    /// Its server has a timer inside that ends it.
    pub(crate) async fn timed(trouble: Option<Trouble>) -> Self {
        Self::make(trouble, true).await
    }

    async fn make(trouble: Option<Trouble>, is_timed: bool) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let fake = Fake::at(home.root());
        let doors = fake.answer_ssh(1);
        if is_timed {
            fake.end_by_timers_inside();
        }
        let store = Store::open(&home).expect("a database");
        let node = Node::load(&home).expect("a node").id;
        let machines = crate::IS_LINKED.then(|| fake.work_over_a_link());
        if let Some(trouble) = trouble {
            fake.make_trouble(Operation::Start, trouble);
        }
        let (record, login) = rent(&home, &fake, &node, is_timed).await;
        store.write(|write| write.put(&record)).expect("written");
        Self {
            doors,
            home,
            store,
            fake,
            node,
            record,
            limits: SHORT,
            login,
            _machines: machines,
            _dir: dir,
        }
    }

    pub(crate) fn host(&self) -> Host<'_> {
        Host {
            reach: if crate::IS_LINKED {
                Reach::of(|| Ok(Box::new(self.fake.clone())))
            } else {
                Reach::ssh()
            },
            home: &self.home,
            store: &self.store,
            node: &self.node,
            clock: &self.fake,
            record: &self.record,
            limits: self.limits,
        }
    }

    /// The provider's own ID of the server.
    pub(crate) fn machine(&self) -> &str {
        let server = self.record.server().expect("a server");
        server.provider_id.as_deref().expect("an ID")
    }

    /// The home of the server's user.
    pub(crate) fn home_there(&self) -> PathBuf {
        if crate::IS_LINKED {
            return self.fake.home_on(self.machine());
        }
        self.doors.home()
    }

    /// A program in here is found on the server before the system's own.
    pub(crate) fn programs_there(&self) -> PathBuf {
        if crate::IS_LINKED {
            return self.fake.programs_on(self.machine());
        }
        self.doors.programs()
    }

    /// Every connection breaks now, as when a cable is pulled and the computer notices.
    pub(crate) fn cut(&self) {
        if crate::IS_LINKED {
            self.fake.cut_links();
        } else {
            self.doors.cut();
        }
    }

    /// The connections that are open now go silent and stay open.
    pub(crate) fn freeze(&self) {
        if crate::IS_LINKED {
            self.fake.silence_links();
        } else {
            self.doors.freeze();
        }
    }

    /// New connections work again. Over ssh they always do.
    pub(crate) fn mend(&self) {
        if crate::IS_LINKED {
            self.fake.mend_links();
        }
    }

    pub(crate) fn access(&self) -> Access {
        Access::new(&self.home, &self.record.id, SHORT)
    }

    pub(crate) async fn try_run(&self, words: &[&str]) -> Result<Ran, Refusal> {
        self.run_with(words, None, Ends::default(), &Asked::default())
            .await
    }

    pub(crate) async fn run_with(
        &self,
        words: &[&str],
        folder: Option<&str>,
        ends: Ends,
        asked: &Asked,
    ) -> Result<Ran, Refusal> {
        let command: Vec<OsString> = words.iter().map(OsString::from).collect();
        let wanted = Wanted {
            command: &command,
            folder: folder.map(str::as_ref),
            samples: false,
        };
        self.host().run(&wanted, ends, asked).await
    }

    /// The same, with samples of the server.
    pub(crate) async fn run_sampled(&self, words: &[&str], asked: &Asked) -> Result<Ran, Refusal> {
        let command: Vec<OsString> = words.iter().map(OsString::from).collect();
        let wanted = Wanted {
            command: &command,
            folder: None,
            samples: true,
        };
        self.host().run(&wanted, Ends::default(), asked).await
    }

    /// Runs it, and gives its code with what it printed.
    pub(crate) async fn run(&self, words: &[&str]) -> (u8, String, String) {
        let ran = self.try_run(words).await.expect("it ran");
        assert!(ran.is_whole);
        (ran.exit_code, read(&ran.stdout), read(&ran.stderr))
    }

    /// The records of what ran, oldest first.
    pub(crate) fn runs(&self) -> Vec<(Record, Run)> {
        let all = self.store.list(false).expect("read").sound;
        let run = |record: Record| match record.body.clone() {
            Body::Run(run) => Some((record, run)),
            _ => None,
        };
        all.into_iter().filter_map(run).collect()
    }
}

/// What a start does, without its proofs.
async fn rent(home: &Home, fake: &Fake, node: &NodeId, is_timed: bool) -> (Record, String) {
    let now = fake.now();
    let id = random::record_id(now).expect("an ID");
    let access = Access::new(home, &id, SHORT);
    let end = now + SignedDuration::from_hours(2);
    let keys = if crate::IS_LINKED {
        Keys {
            login: String::new(),
            host: String::new(),
        }
    } else {
        access.make_keys().await.expect("keys")
    };
    let order = Order {
        tag: id.clone(),
        name: "demo".to_owned(),
        project: None,
        server_type: TYPE.to_owned(),
        region: REGION.to_owned(),
        capacity: Capacity::OnDemand,
        end,
        boot: boot(&id, &keys, is_timed.then_some(end)),
        keys,
        wishes: anyrig_provider_contract::Wishes::default(),
    };
    let login = order.keys.login.clone();
    let machine = fake.start(&order).await.expect("started");
    if crate::IS_LINKED {
        let mark = Mark {
            server: id.clone(),
            project: None,
            asked_at: now,
            planned_end: end,
            pending: true,
        };
        let settled = Access::settle_in(home, SHORT, (fake, &machine.id), &mark).await;
        settled.expect("the first contact");
    } else {
        // One that turned itself off while it booted has none.
        if let Some(address) = fake.address(&machine.id).await.expect("an answer") {
            access.point_at(&address).expect("written");
        }
        access.drop_host_key().expect("deleted");
    }
    let record = Record {
        version: RECORD_VERSION,
        id,
        owner: node.clone(),
        requester: node.clone(),
        name: "demo".to_owned(),
        description: String::new(),
        project: Some("loom".to_owned()),
        account: Account {
            provider: NAME.to_owned(),
            profile: "test".to_owned(),
            account_id: "account-1".to_owned(),
        },
        labels: BTreeMap::new(),
        created_at: now,
        changed_at: now,
        body: Body::Server(Server {
            state: ServerState::Proved,
            provider_id: Some(machine.id),
            parts: machine.parts,
            region: REGION.to_owned(),
            server_type: TYPE.to_owned(),
            capacity: Capacity::OnDemand,
            price_per_hour: PRICE,
            own_price: None,
            after_end_per_hour: None,
            reserved_end: end,
            proved_end: Some(end),
            started_at: machine.started_at,
            gone_at: None,
            is_end_unknown: false,
            is_linked: crate::IS_LINKED,
            not_running_since: None,
            request: None,
            group: None,
            job: None,
        }),
    };
    (record, login)
}

pub(crate) fn read(path: &Path) -> String {
    String::from_utf8(fs::read(path).expect("it is kept")).expect("text")
}

impl Heard {
    pub(crate) fn end(&self) -> Option<Box<dyn Write + Send>> {
        Some(Box::new(self.clone()))
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        self.0.lock().expect("no panic").clone()
    }

    /// Returns once this was written.
    pub(crate) async fn hears(&self, text: &str) {
        let has = |all: &[u8]| all.windows(text.len()).any(|part| part == text.as_bytes());
        let looks = async {
            while !has(&self.bytes()) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        };
        let most = Duration::from_secs(20);
        tokio::time::timeout(most, looks)
            .await
            .unwrap_or_else(|_| panic!("{text:?} never came"));
    }
}

impl Write for Heard {
    fn write(&mut self, piece: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("no panic").extend_from_slice(piece);
        Ok(piece.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
