//! A server at the fake provider with its record, as a start leaves it.

use std::collections::BTreeMap;

use anyrig_access::{Access, Entry, boot};
use anyrig_base::{clock::Clock, home::Home, node::Node, random};
use anyrig_fake::{Doors, Fake, NAME, Operation, PRICE, REGION, TYPE, Trouble};
use anyrig_provider_contract::{Order, Provider};
use anyrig_types::{
    id::NodeId,
    record::{Body, RECORD_VERSION, Record},
    server::{Account, Capacity, Server, ServerState},
};
use jiff::SignedDuration;

use crate::rig::{Rig, SHORT};

pub(crate) const IS_OWN: bool = false;
pub(crate) type Behind = Doors;

pub(crate) struct More {
    /// The key that opens the server.
    pub(crate) login: String,
}

impl Rig {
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
        let node = Node::load(&home).expect("a node").id;
        if let Some(trouble) = trouble {
            fake.make_trouble(Operation::Start, trouble);
        }
        let (record, login) = rent(&home, &fake, &node, is_timed).await;
        Self::of(dir, home, fake, (record, doors, More { login }))
    }

    /// Only an own server stands in config.toml.
    #[expect(clippy::unused_self, reason = "an own server has one")]
    pub(crate) const fn entry(&self) -> Option<Entry> {
        None
    }
}

/// What a start does, without its proofs.
async fn rent(home: &Home, fake: &Fake, node: &NodeId, is_timed: bool) -> (Record, String) {
    let now = fake.now();
    let id = random::record_id(now).expect("an ID");
    let access = Access::new(home, &id, SHORT);
    let end = now + SignedDuration::from_hours(2);
    let keys = access.make_keys().await.expect("keys");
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
    // One that turned itself off while it booted has none.
    if let Some(address) = fake.address(&machine.id).await.expect("an answer") {
        access.point_at(&address).expect("written");
    }
    access.drop_host_key().expect("deleted");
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
            after_end_per_hour: None,
            reserved_end: end,
            proved_end: Some(end),
            started_at: machine.started_at,
            gone_at: None,
            not_running_since: None,
            request: None,
            group: None,
            job: None,
        }),
    };
    (record, login)
}
