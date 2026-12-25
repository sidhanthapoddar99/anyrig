//! The rules about money, over a small Console on this computer.

mod console;
mod ends;
mod prices;
mod public;
mod starts;
mod wire;

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::{Arc, Mutex},
};

use anyrig_base::{clock::Clock, home::Home, manners::Manners, pace::Pace};
use anyrig_http::Place;
use anyrig_provider_contract::{Keys, Order, Wishes};
use anyrig_types::{id::RecordId, server::Capacity};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use tempfile::TempDir;

use crate::{Akash, Settings};
use console::World;

const KEY: &str = "ac.sk.test-key";
const HOST_KEY: &str = "-----BEGIN KEY-----\nvery secret\n-----END KEY-----\n";

/// A clock that only moves when somebody waits on it.
#[derive(Clone)]
struct Hands(Arc<Mutex<Timestamp>>);

impl Hands {
    fn read(&self) -> Timestamp {
        *self.0.lock().expect("the clock")
    }

    fn turn(&self, time: SignedDuration) {
        let mut now = self.0.lock().expect("the clock");
        *now += time;
    }
}

#[async_trait]
impl Clock for Hands {
    fn now(&self) -> Timestamp {
        self.read()
    }

    async fn sleep(&self, time: SignedDuration) {
        self.turn(time);
    }
}

/// Where the calls of a test are counted.
fn calls_of(folder: &TempDir) -> Home {
    Home::at(&folder.path().join("calls")).expect("a home")
}

/// anyrig's side and the Console's side, with one clock.
struct Bench {
    akash: Akash,
    world: Arc<Mutex<World>>,
    hands: Hands,
    home: TempDir,
}

impl Bench {
    fn new() -> Self {
        let home = tempfile::tempdir().expect("a folder");
        let logins = home.path().join("akt");
        write_key(&logins, KEY);
        let now = "2026-12-25T12:00:00Z".parse().expect("a time");
        let hands = Hands(Arc::new(Mutex::new(now)));
        let world = Arc::new(Mutex::new(World::new(hands.clone())));
        let settings = Settings {
            profile: "work".to_owned(),
            place: Place::At(wire::serve(world.clone())),
            home: home.path().join("home"),
            clock: Box::new(hands.clone()),
            manners: Manners::of(&calls_of(&home), "akash", "work"),
        };
        fs::create_dir_all(&settings.home).expect("a home");
        Self {
            akash: Akash::new(settings, Some(logins)),
            world,
            hands,
            home,
        }
    }

    fn pace(&self) -> Pace {
        Pace::of(&calls_of(&self.home), "akash", "work")
    }

    /// What the Console holds or counted.
    fn see<T>(&self, look: impl FnOnce(&mut World) -> T) -> T {
        look(&mut self.world.lock().expect("the world"))
    }

    fn order(&self, server_type: &str, time: SignedDuration) -> Order {
        Order {
            tag: tag(),
            name: "anyrig-test".to_owned(),
            project: Some("web".to_owned()),
            server_type: server_type.to_owned(),
            region: "anywhere".to_owned(),
            capacity: Capacity::OnDemand,
            end: self.hands.read() + time,
            keys: Keys {
                login: "ssh-ed25519 AAAA anyrig".to_owned(),
                host: HOST_KEY.to_owned(),
            },
            boot: String::new(),
            wishes: Wishes::default(),
        }
    }
}

fn tag() -> RecordId {
    // It was made at the moment that the clock of the bench starts with.
    let start: Timestamp = "2026-12-25T12:00:00Z".parse().expect("a time");
    let millis = u64::try_from(start.as_millisecond()).expect("after 1970");
    RecordId::from_parts(millis, [7; 10])
}

fn write_key(logins: &Path, key: &str) {
    let folder = logins.join("contexts").join("work");
    fs::create_dir_all(&folder).expect("a folder");
    let file = folder.join("console-api-key");
    fs::write(&file, key).expect("a key");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("its rights");
}
