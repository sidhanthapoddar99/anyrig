//! One home with one account at the fake provider.

use std::collections::BTreeMap;

use anyrig_base::{clock::Clock, files, home::Home, node::Node, random};
use anyrig_caps::Book;
use anyrig_config::Config;
use anyrig_fake::{Fake, KEPT_PRICE, NAME, PRICE, PRICE_OF_ASKING, REGION, TYPE, UNITS};
use anyrig_money::{
    Account, Comparison, Desk, Month,
    fetch::{Ask, How},
};
use anyrig_provider_contract::{Label, Provider};
use anyrig_store::{
    Store,
    money::{KeptBill, KeptLine, KeptTags, Of},
};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    kept::{Kept, KeptState, Size, UseFor, What},
    money::Usd,
    own::OwnServer,
    record::{Body, RECORD_VERSION, Record, Reservation},
    server::{self, Capacity, Server, ServerState},
    units::OwnPrice,
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

pub(crate) const ACCOUNT: &str = "main";
const PROFILE: &str = "test";
const ACCOUNT_ID: &str = "account-1";

/// A server that was asked for and that nobody has seen.
fn in_units(server: &mut Server) {
    server.own_price = Some(Box::new(OwnPrice {
        unit: UNITS.to_owned(),
        thousandths_per_hour: 3600,
        rate: None,
    }));
}

fn wanted(end: Timestamp) -> Server {
    Server {
        state: ServerState::Wanted,
        provider_id: None,
        parts: Vec::new(),
        region: REGION.to_owned(),
        server_type: TYPE.to_owned(),
        capacity: Capacity::OnDemand,
        price_per_hour: PRICE,
        own_price: None,
        beside: anyrig_types::server::Beside::default(),
        after_end_per_hour: None,
        reserved_end: end,
        proved_end: None,
        started_at: None,
        gone_at: None,
        is_end_unknown: false,
        is_linked: false,
        not_running_since: None,
        request: None,
        group: None,
        taking: anyrig_types::server::Taking::default(),
        job: None,
        from: None,
    }
}

/// One that is ready, and whose size somebody has read.
fn kept(what: What, its: String, now: Timestamp, gib: u64) -> Body {
    let bytes = gib << 30;
    Body::Kept(Kept {
        what,
        state: KeptState::Ready,
        provider_id: Some(its),
        parts: Vec::new(),
        region: REGION.to_owned(),
        of: None,
        use_for: (what == What::Bucket).then_some(UseFor::Files),
        delete_on: now + SignedDuration::from_hours(90 * 24),
        most_bytes: bytes,
        size: Some(Size { at: now, bytes }),
        coming: 0,
        size_is_most: what != What::Bucket,
        per_gib_month: KEPT_PRICE,
        arch: None,
        disk_gib: None,
        built: None,
        made_at: Some(now),
        gone_at: None,
        files_go: None,
    })
}

pub(crate) struct Rig {
    _dir: tempfile::TempDir,
    pub(crate) home: Home,
    pub(crate) fake: Fake,
    pub(crate) config: Config,
    /// Servers of this computer that the database knows nothing about.
    pub(crate) lost: Vec<RecordId>,
    node: Node,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let text =
            format!("[accounts.{ACCOUNT}]\nprovider = \"{NAME}\"\nprofile = \"{PROFILE}\"\n");
        files::write_private(&home.config(), text.as_bytes()).expect("written");
        let config = Config::read(&home.config(), &[NAME]).expect("a config");
        Self {
            fake: Fake::at(home.root()),
            node: Node::load(&home).expect("a node"),
            home,
            config,
            lost: Vec::new(),
            _dir: dir,
        }
    }

    pub(crate) fn pass(&self, hours: i64) {
        self.fake.pass_time(SignedDuration::from_hours(hours));
    }

    pub(crate) fn store(&self) -> Store {
        Store::open(&self.home).expect("a database")
    }

    /// Lets a server run for so many hours from now, and ends it.
    pub(crate) fn ran(&self, name: &str, hours: i64) -> RecordId {
        self.ran_on(name, hours, 0)
    }

    /// The same for one that runs on for so many hours after its record says that it is gone.
    pub(crate) fn ran_on(&self, name: &str, hours: i64, more: i64) -> RecordId {
        self.ran_as(name, (hours, more), |_| {})
    }

    /// The same for one that had this part.
    pub(crate) fn ran_with(&self, name: &str, hours: i64, part: &str) -> RecordId {
        self.ran_as(name, (hours, 0), |its| its.parts.push(part.to_owned()))
    }

    /// One whose account pays in units, 3.6 of them an hour. Without hours nobody knows how long it ran.
    pub(crate) fn pays_in_units(&self, name: &str, hours: Option<i64>) -> Option<RecordId> {
        if let Some(hours) = hours {
            return Some(self.ran_as(name, (hours, 0), in_units));
        }
        let now = self.fake.now();
        let mut server = wanted(now);
        in_units(&mut server);
        let id = random::record_id(now).expect("an ID");
        self.write(name, id, now, Body::Server(server));
        None
    }

    /// The same for one that was gone half a second after it started.
    pub(crate) fn pays_in_units_and_blinks(&self, name: &str) -> RecordId {
        self.ran_as(name, (0, 0), |its| {
            in_units(its);
            let half = SignedDuration::from_millis(500);
            its.gone_at = its.started_at.map(|at| at + half);
        })
    }

    /// The same as [`Self::ran`] at another price for an hour.
    pub(crate) fn ran_at(&self, name: &str, hours: i64, price: Usd) -> RecordId {
        self.ran_as(name, (hours, 0), |its| its.price_per_hour = price)
    }

    pub(crate) fn now(&self) -> Timestamp {
        self.fake.now()
    }

    /// A bucket that anyrig made here, with a file of so many GiB.
    pub(crate) async fn keeps(&self, name: &str, gib: u64) -> RecordId {
        let now = self.fake.now();
        let tag = random::record_id(now).expect("an ID");
        let label = Label {
            tag: tag.clone(),
            name: name.to_owned(),
            project: Some("loom".to_owned()),
            until: None,
        };
        let buckets = self.fake.buckets().expect("it has buckets");
        let its = buckets.make_bucket(REGION, &label).await.expect("made").id;
        self.fake.put_large_by_hand(&its, "file", gib << 30);
        self.write(name, tag.clone(), now, kept(What::Bucket, its, now, gib));
        tag
    }

    /// A snapshot of so many GiB that anyrig knows only by the provider's own ID, because the bill shows no tag of it.
    pub(crate) fn keeps_a_snapshot(&self, name: &str, gib: u64) -> RecordId {
        let now = self.fake.now();
        let id = random::record_id(now).expect("an ID");
        let its = self.fake.keep_snapshot(gib << 30);
        self.write(name, id.clone(), now, kept(What::Snapshot, its, now, gib));
        id
    }

    /// An own server, as adding one writes it down.
    pub(crate) fn has_an_own_server(&self, name: &str) {
        let now = self.fake.now();
        let own = OwnServer {
            host_key: "ssh-ed25519 AAAA".to_owned(),
            fingerprint: "SHA256:x".to_owned(),
            confirmed_at: now,
            asked: None,
            checked: None,
            forgotten_at: None,
        };
        let id = random::record_id(now).expect("an ID");
        self.write(name, id, now, Body::OwnServer(own));
    }

    fn ran_as(
        &self,
        name: &str,
        (hours, more): (i64, i64),
        change: impl FnOnce(&mut Server),
    ) -> RecordId {
        let started = self.fake.now();
        let tag = random::record_id(started).expect("an ID");
        let its = self.fake.start_elsewhere(name, &tag);
        self.pass(hours);
        let gone = self.fake.now();
        self.pass(more);
        self.fake.end_in_console(&its);
        let mut server = Server {
            state: ServerState::Gone,
            provider_id: Some(its),
            proved_end: Some(gone),
            started_at: Some(started),
            gone_at: Some(gone),
            ..wanted(gone)
        };
        change(&mut server);
        // A begun hour counts whole, as anyrig writes it down.
        let time = gone
            .duration_since(started)
            .max(SignedDuration::from_hours(1));
        let spent = server.price_per_hour.per_hour_for(time);
        let spent = spent.expect("a small sum");
        self.write(name, tag.clone(), started, Body::Server(server));
        let aside = Reservation {
            server: tag.clone(),
            amount: spent,
            spent: Some(spent),
        };
        let id = random::record_id(started).expect("an ID");
        self.write(name, id, started, Body::Reservation(aside));
        tag
    }

    /// Writes down a start whose answer never came, so nobody knows what it costs.
    pub(crate) fn asked_for(&self, name: &str) -> RecordId {
        let now = self.fake.now();
        let id = random::record_id(now).expect("an ID");
        self.write(name, id.clone(), now, Body::Server(wanted(now)));
        id
    }

    /// Keeps this bill of a month as the provider's answer of now.
    pub(crate) fn told(&self, month: &str, until: Option<Timestamp>, lines: Vec<KeptLine>) {
        let bill = KeptBill {
            month: month.to_owned(),
            zone: "UTC".to_owned(),
            read_at: self.fake.now(),
            counted_until: until,
            is_final: false,
            tags: KeptTags::Seen,
            lines,
        };
        let of = Of {
            provider: NAME,
            profile: PROFILE,
            account_id: ACCOUNT_ID,
        };
        self.store()
            .write(|write| write.keep_bill(of, &bill))
            .expect("kept");
    }

    fn write(&self, name: &str, id: RecordId, at: Timestamp, body: Body) {
        let record = Record {
            version: RECORD_VERSION,
            id,
            owner: self.node.id.clone(),
            requester: self.node.id.clone(),
            name: name.to_owned(),
            description: String::new(),
            project: Some("loom".to_owned()),
            account: server::Account {
                provider: NAME.to_owned(),
                profile: PROFILE.to_owned(),
                account_id: ACCOUNT_ID.to_owned(),
            },
            labels: BTreeMap::new(),
            created_at: at,
            changed_at: at,
            body,
        };
        self.store()
            .write(|write| write.put(&record))
            .expect("written");
    }

    pub(crate) fn ask(&self, how: How) -> Ask<'_> {
        Ask {
            home: &self.home,
            provider: &self.fake,
            profile: PROFILE,
            began: self.fake.now(),
            clock: &self.fake,
            how,
        }
    }

    pub(crate) async fn asked(&self, month: Month, how: How) -> Result<(), Refusal> {
        self.ask(how).bill(month).await
    }

    /// Works on what is kept, as every screen does.
    pub(crate) fn at_desk<T>(&self, work: impl FnOnce(Desk<'_>, &Book<'_>) -> T) -> T {
        let (store, now) = (self.store(), self.fake.now());
        let records = store.list(false).expect("read");
        let zone = TimeZone::UTC;
        let book = Book::open(&records, &self.lost, &self.config, now, &zone).expect("a book");
        let desk = Desk {
            store: &store,
            config: &self.config,
            now,
            zone: &zone,
            lost: &[],
        };
        work(desk, &book)
    }

    pub(crate) fn compared(&self, month: Month) -> Comparison {
        self.at_desk(|desk, book| {
            let account = Account {
                name: ACCOUNT,
                provider: NAME,
                profile: PROFILE,
                billing: Ok(("UTC", PRICE_OF_ASKING)),
                problem: None,
            };
            Comparison::of(desk, book, month, account).expect("compared")
        })
    }
}
