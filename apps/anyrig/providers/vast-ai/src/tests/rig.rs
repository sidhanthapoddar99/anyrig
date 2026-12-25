//! A provider with a login of its own, over a small Vast.ai and a clock that moves only when it is told to.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use anyrig_base::{clock::Clock, home::Home, manners::Manners};
use anyrig_http::Place;
use anyrig_provider_contract::{Keys, Order, Wishes};
use anyrig_types::{id::RecordId, money::Usd, server::Capacity};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use serde_json::json;
use tempfile::TempDir;

use super::stand_in::{KEY, STARTED, StandIn, World};
use crate::{Settings, VastAi, floor::tests::offer};

/// It moves only when somebody sleeps by it.
#[derive(Clone)]
pub(super) struct TestClock(Arc<Mutex<Timestamp>>);

impl TestClock {
    pub(super) fn pass(&self, time: SignedDuration) {
        *self.0.lock().expect("a time") += time;
    }
}

#[async_trait]
impl Clock for TestClock {
    fn now(&self) -> Timestamp {
        *self.0.lock().expect("a time")
    }

    async fn sleep(&self, time: SignedDuration) {
        self.pass(time);
    }
}

pub(super) struct Rig {
    pub(super) vast: VastAi,
    pub(super) there: StandIn,
    pub(super) clock: TestClock,
    pub(super) home: Home,
    _folder: TempDir,
}

pub(super) fn world() -> World {
    World {
        offers: vec![offer()],
        credit: json!(10.5),
        ..World::default()
    }
}

pub(super) fn rig(world: World) -> Rig {
    let folder = tempfile::tempdir().expect("a folder");
    let key_file = folder.path().join("vast_api_key");
    std::fs::write(&key_file, KEY).expect("written");
    let there = StandIn::open(world);
    let started = Timestamp::from_second(STARTED).expect("a time");
    let clock = TestClock(Arc::new(Mutex::new(started)));
    let home = Home::at(&folder.path().join("home")).expect("a home");
    let vast = VastAi::new(Settings {
        profile: "default".to_owned(),
        key_file: Some(key_file),
        place: Place::At(there.at),
        only_data_centers: false,
        clock: Box::new(clock.clone()),
        patience: Duration::from_secs(60),
        manners: Manners::of(&home, "vast-ai", "default"),
    });
    Rig {
        vast,
        there,
        clock,
        home,
        _folder: folder,
    }
}

pub(super) fn tag() -> RecordId {
    RecordId::from_parts(STARTED.unsigned_abs() * 1000, [3; 10])
}

/// What the one offer costs in an hour, and each rental of the small Vast.ai.
pub(super) fn agreed() -> Usd {
    Usd::from_micros(350_100)
}

/// Three hours of the one offer, at the price that it had.
pub(super) fn order() -> Order {
    let end = STARTED + 3 * 3600;
    Order {
        tag: tag(),
        name: "a test".to_owned(),
        project: Some("web".to_owned()),
        server_type: "1x-rtx-4090-64356375".to_owned(),
        region: "US".to_owned(),
        capacity: Capacity::OnDemand,
        end: Timestamp::from_second(end).expect("a time"),
        keys: Keys {
            login: "ssh-ed25519 AAAA anyrig".to_owned(),
            host: "a host key".to_owned(),
        },
        boot: "the first process".to_owned(),
        wishes: Wishes {
            most_per_hour: Some(agreed()),
            ..Wishes::default()
        },
    }
}
