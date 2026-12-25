//! An account at a stand-in for Google Colab, and a clock that only the test moves.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use anyrig_base::{clock::Clock, home::Home, manners::Manners, random};
use anyrig_google_colab::{Colab, Programs, Settings};
use anyrig_google_colab_stand_in::StandIn;
use anyrig_http::Place;
use anyrig_provider_contract::{
    Failure, Keys, Machine, Order, Provider, Wishes,
    link::{Link, Outcome},
};
use anyrig_types::{id::RecordId, server::Capacity};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

/// It stands still until somebody waits on it.
#[derive(Clone)]
pub(crate) struct Hands(Arc<Mutex<Timestamp>>);

#[async_trait]
impl Clock for Hands {
    fn now(&self) -> Timestamp {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn sleep(&self, time: SignedDuration) {
        self.pass(time);
    }
}

impl Hands {
    pub(crate) fn pass(&self, time: SignedDuration) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) += time;
    }
}

pub(crate) struct Rig {
    pub(crate) stand_in: StandIn,
    pub(crate) clock: Hands,
    pub(crate) colab: Colab,
    pub(crate) home: PathBuf,
    _dir: tempfile::TempDir,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let home = dir.path().join("home");
        Home::at(&home).expect("a home");
        StandIn::write_client(&home.with_file_name("client.json"));
        let start = "2026-12-25T10:00:00Z".parse().expect("a time");
        let clock = Hands(Arc::new(Mutex::new(start)));
        let stand_in = StandIn::open(dir.path(), Box::new(clock.clone()));
        // Only the name of the folder is looked at. Nobody opens it, and the programs are the stand-in's.
        let own = std::env::home_dir().expect("a home folder");
        stand_in.takes_only_folder(own.join(".config/gcloud-colab"));
        let colab = Colab::new(settings(&stand_in, &clock, &home));
        Self {
            stand_in,
            clock,
            colab,
            home,
            _dir: dir,
        }
    }

    /// The same account, as the next command opens it.
    pub(crate) fn again(&self) -> Colab {
        Colab::new(settings(&self.stand_in, &self.clock, &self.home))
    }

    pub(crate) fn order(&self, server_type: &str) -> Order {
        let now = self.clock.now();
        Order {
            tag: random::record_id(now).expect("an ID"),
            name: "trial & error".to_owned(),
            project: Some("loom <bench>".to_owned()),
            server_type: server_type.to_owned(),
            region: "colab".to_owned(),
            capacity: Capacity::OnDemand,
            end: now + SignedDuration::from_hours(4),
            keys: Keys {
                login: String::new(),
                host: String::new(),
            },
            boot: String::new(),
            wishes: Wishes::default(),
        }
    }

    /// A session with an ID of anyrig, without the start that belongs to it, and the way into it.
    pub(crate) async fn session(&self) -> (String, Box<dyn Link>) {
        let tag = random::record_id(self.clock.now()).expect("an ID");
        let id = id_of(&tag);
        self.stand_in.add(&id, "T4");
        let link = self.link(&id).await;
        (id, link)
    }

    pub(crate) async fn link(&self, id: &str) -> Box<dyn Link> {
        let link = self.again().link(id).await.expect("known");
        link.expect("Colab has no ssh")
    }

    /// The path of a file in the session, as the code there names it.
    pub(crate) fn path(&self, id: &str, name: &str) -> String {
        self.stand_in.files(id).join(name).display().to_string()
    }

    /// Starts a session of this type and gives its ID.
    pub(crate) async fn start(&self, server_type: &str) -> Result<Machine, Failure> {
        self.colab.start(&self.order(server_type)).await
    }

    /// Every file in the home of anyrig, in one text.
    pub(crate) fn written(&self) -> String {
        let mut all = String::new();
        let mut folders = vec![self.home.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).expect("a folder") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let bytes = std::fs::read(path).expect("read");
                    all.push_str(&String::from_utf8_lossy(&bytes));
                }
            }
        }
        all
    }
}

/// The ID that a session has at Google when it belongs to this record.
pub(crate) fn id_of(tag: &RecordId) -> String {
    tag.as_str().replace('_', "-")
}

fn settings(stand_in: &StandIn, clock: &Hands, home: &std::path::Path) -> Settings {
    Settings {
        profile: "colab".to_owned(),
        // Never the place where the person who runs the tests has one.
        client_file: Some(home.with_file_name("client.json")),
        programs: Programs {
            gcloud: Some(stand_in.gcloud()),
            colab: Some(stand_in.colab()),
        },
        place: Place::At(stand_in.address()),
        home: home.to_owned(),
        clock: Box::new(clock.clone()),
        manners: Manners::of(&Home::at(home).expect("a home"), "google-colab", "colab"),
    }
}

/// Runs the code and gives what it printed too.
pub(crate) async fn run(link: &dyn Link, code: &str) -> (Result<Outcome, Failure>, String) {
    let mut said = Vec::new();
    let outcome = link
        .code(code, &mut |bytes| said.extend_from_slice(bytes))
        .await;
    (outcome, String::from_utf8(said).expect("text"))
}

/// Waits until something holds, on the real clock, because the stand-in's programs run on that one.
pub(crate) async fn until(what: &str, holds: impl Fn() -> bool) {
    for _ in 0..1000 {
        if holds() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it never came to this: {what}");
}
