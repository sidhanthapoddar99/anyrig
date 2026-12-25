//! What the tests here share: a home with servers and runs in its records that nobody had to start, and a clock that
//! a test can move.

use std::{collections::BTreeMap, time::Duration};

use anyrig_actions::Providers;
use anyrig_base::{clock::Clock, files, home::Home, node::Node, random};
use anyrig_fake::{Fake, NAME, REGION};
use anyrig_inventory::{
    Inventory, Program,
    view::{ServiceView, Snapshot},
};
use anyrig_store::Store;
use anyrig_types::{
    id::{NodeId, RecordId},
    look::{Cpu, Filled, GpuLook, Look, Net},
    money::Usd,
    own::{OWN, OwnServer},
    record::{Body, RECORD_VERSION, Record, Run},
    sample::{Sample, Sampled},
    server::{Account, Capacity, Server, ServerState},
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

use crate::{Asked, notices, of_servers, view::ServersUse};

pub(crate) const HOUR: SignedDuration = SignedDuration::from_hours(1);
const FIVE: SignedDuration = SignedDuration::from_mins(5);

pub(crate) const PROVIDERS: Providers = Providers {
    names: &[NAME],
    title: |name| name,
    is_built: |_| true,
    is_tried: |_| false,
    open: |_, profile, _, home| Ok(Box::new(Fake::at(home.root()).with_login(profile))),
    policy: |_| None,
    clock: |home| Box::new(Fake::at(home)),
    answer: Duration::from_secs(3),
    wake: |_| {},
};

pub(crate) struct Rig {
    _dir: tempfile::TempDir,
    pub(crate) home: Home,
    pub(crate) store: Store,
    pub(crate) fake: Fake,
    pub(crate) inventory: Inventory,
    node: NodeId,
}

impl Rig {
    pub(crate) fn new(config: &str) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        files::write_private(&home.config(), config.as_bytes()).expect("written");
        let program = Program {
            version: "1.2.3".to_owned(),
            providers: Vec::new(),
            newer: |_| None,
            service: |_| ServiceView::default(),
            notices: &[notices],
        };
        let fake = Fake::at(home.root());
        fake.count();
        Self {
            node: Node::load(&home).expect("a node").id,
            store: Store::open(&home).expect("a database"),
            inventory: Inventory::new(home.clone(), program, Box::new(fake.clone()), TimeZone::UTC),
            fake,
            home,
            _dir: dir,
        }
    }

    pub(crate) fn now(&self) -> Timestamp {
        self.fake.now()
    }

    pub(crate) fn passes(&self, time: SignedDuration) {
        self.fake.pass_time(time);
    }

    fn put(&self, name: &str, provider: &str, at: Timestamp, body: Body) -> RecordId {
        let millis = u64::try_from(at.as_millisecond()).expect("after 1970");
        let id = RecordId::from_parts(millis, random::bytes().expect("random bytes"));
        let record = Record {
            version: RECORD_VERSION,
            id: id.clone(),
            owner: self.node.clone(),
            requester: self.node.clone(),
            name: name.to_owned(),
            description: String::new(),
            project: None,
            account: Account {
                provider: provider.to_owned(),
                profile: "p".to_owned(),
                account_id: "1".to_owned(),
            },
            labels: BTreeMap::new(),
            created_at: at,
            changed_at: at,
            body,
        };
        self.changes(&record);
        id
    }

    pub(crate) fn changes(&self, record: &Record) {
        let written = self.store.write(|change| change.put(record));
        written.expect("written");
    }

    /// A rented server that started now and ends in a year. `with` changes what it says of itself.
    pub(crate) fn server(
        &self,
        name: &str,
        dollars: &str,
        with: impl FnOnce(&mut Server),
    ) -> RecordId {
        // No two of them at one moment, because then nobody knows which comes first.
        self.passes(SignedDuration::from_secs(1));
        let end = self.now() + SignedDuration::from_hours(24 * 365);
        let mut server = Server {
            state: ServerState::Proved,
            provider_id: Some(format!("i-{name}")),
            parts: Vec::new(),
            region: REGION.to_owned(),
            server_type: "c7a.8xlarge".to_owned(),
            capacity: Capacity::OnDemand,
            price_per_hour: Usd::parse(dollars).expect("an amount"),
            own_price: None,
            beside: anyrig_types::server::Beside::default(),
            after_end_per_hour: None,
            reserved_end: end,
            proved_end: Some(end),
            started_at: Some(self.now()),
            gone_at: None,
            is_end_unknown: false,
            is_linked: false,
            not_running_since: None,
            request: None,
            group: None,
            taking: anyrig_types::server::Taking::default(),
            job: None,
            from: None,
        };
        with(&mut server);
        self.put(name, NAME, self.now(), Body::Server(server))
    }

    /// One of the person's own, that stands in the config by this name.
    pub(crate) fn own(&self, name: &str) -> RecordId {
        let own = OwnServer {
            host_key: format!("ssh-ed25519 {name}"),
            fingerprint: format!("SHA256:{name}"),
            confirmed_at: self.now(),
            asked: None,
            checked: None,
            forgotten_at: None,
        };
        self.put(name, OWN, self.now(), Body::OwnServer(own))
    }

    /// A command that took so long, and ended now with 0.
    pub(crate) fn ran(&self, server: &RecordId, took: SignedDuration) -> RecordId {
        let run = Run {
            ended_at: Some(self.now()),
            exit_code: Some(0),
            ..Run::new(server.clone(), vec!["train".to_owned()])
        };
        self.put("train", NAME, self.now() - took, Body::Run(run))
    }

    /// The same, with a sample for each second of it. Its server has 32 cores and 64 GiB, and it used so many
    /// thousandths of those cores and so many bytes.
    pub(crate) fn ran_sampled(
        &self,
        server: &RecordId,
        took: SignedDuration,
        (cpu, memory): (u32, u64),
    ) -> RecordId {
        let id = self.ran(server, took);
        let mut record = self.record(&id);
        let Body::Run(run) = &mut record.body else {
            panic!("a run");
        };
        run.sampled = Some(Sampled {
            from: self.now() - took,
            step: 1,
            cores: Some(32),
            memory: 64 << 30,
            is_of_the_host: false,
            gpus: Some(0),
            gpu_memory: None,
        });
        let last = u32::try_from(took.as_secs()).expect("a short one");
        let one = |second| Sample {
            second,
            seen: 1,
            cpu,
            memory,
            sent: Some(100),
            received: Some(100),
            ..Sample::default()
        };
        let all: Vec<_> = (1..=last).map(one).collect();
        self.store
            .write(|change| {
                change.put(&record)?;
                change.add_samples(&id, &all)
            })
            .expect("written");
        id
    }

    pub(crate) fn record(&self, id: &RecordId) -> Record {
        let row = self.store.get(id).expect("read").expect("it is there");
        let anyrig_store::Row::Sound(record) = row else {
            panic!("damaged");
        };
        *record
    }

    /// Somebody looks at the server every five minutes for so long, from now on. It has one core, which does so many
    /// thousandths of what it can.
    pub(crate) fn seen(&self, server: &RecordId, time: SignedDuration, cpu: u64) {
        let started = self.record(server).created_at;
        let busy = |store: &Store| {
            let last = store.last_look(server).expect("read");
            last.and_then(|look| Some((look.at, look.cpu?.busy)))
        };
        let end = self.now() + time;
        loop {
            let at = self.now();
            let up = |at: Timestamp| at.duration_since(started).as_millis().unsigned_abs() / 10;
            let up = |at| u64::try_from(up(at)).expect("a short time") + 100;
            let done =
                busy(&self.store).map_or(0, |(last, busy)| busy + (up(at) - up(last)) * cpu / 1000);
            let look = Look {
                up: Some(up(at)),
                cpu: Some(Cpu {
                    busy: done,
                    all: up(at),
                }),
                cores: Some(1),
                memory: Some(Filled {
                    used: 100,
                    total: 1000,
                }),
                net: Some(Net {
                    received: 0,
                    sent: 0,
                }),
                gpus: Some(GpuLook::NONE),
                ..Look::at(at)
            };
            let written = self.store.write(|change| change.add_look(server, &look));
            written.expect("written");
            if at >= end {
                return;
            }
            self.passes(FIVE.min(end.duration_since(at)));
        }
    }

    pub(crate) fn read(&self) -> Snapshot {
        self.inventory.read().expect("a snapshot")
    }

    pub(crate) fn servers(&self, asked: &Asked) -> ServersUse {
        of_servers(&self.home, &self.read(), asked).expect("read")
    }
}
