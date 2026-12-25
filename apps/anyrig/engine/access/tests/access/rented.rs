//! What a start at the fake provider asks for, and the record that it leaves. It is the same with ssh and without.

use std::collections::BTreeMap;

use anyrig_fake::{NAME, PRICE, REGION, TYPE};
use anyrig_provider_contract::{Keys, Machine, Order, Wishes};
use anyrig_types::{
    id::{NodeId, RecordId},
    record::{Body, RECORD_VERSION, Record},
    server::{Account, Capacity, Server, ServerState},
};
use jiff::{SignedDuration, Timestamp};

pub(crate) fn end(now: Timestamp) -> Timestamp {
    now + SignedDuration::from_hours(2)
}

pub(crate) fn order(id: &RecordId, end: Timestamp, keys: Keys, boot: String) -> Order {
    Order {
        tag: id.clone(),
        name: "demo".to_owned(),
        project: None,
        server_type: TYPE.to_owned(),
        region: REGION.to_owned(),
        capacity: Capacity::OnDemand,
        end,
        boot,
        keys,
        wishes: Wishes::default(),
    }
}

pub(crate) fn record(node: &NodeId, id: RecordId, now: Timestamp, machine: Machine) -> Record {
    Record {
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
            beside: anyrig_types::server::Beside::default(),
            after_end_per_hour: None,
            reserved_end: end(now),
            proved_end: Some(end(now)),
            started_at: machine.started_at,
            gone_at: None,
            is_end_unknown: false,
            is_linked: crate::IS_LINKED,
            not_running_since: None,
            request: None,
            group: None,
            taking: anyrig_types::server::Taking::default(),
            job: None,
            from: None,
        }),
    }
}
