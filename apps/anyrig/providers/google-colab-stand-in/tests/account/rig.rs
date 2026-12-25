//! An account with a stand-in for Google in front of it, on a clock that moves only when somebody sleeps.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use anyrig_base::{clock::Clock, home::Home, manners::Manners, random};
use anyrig_google_colab::{Programs, Settings, open};
use anyrig_google_colab_stand_in::StandIn;
use anyrig_http::Place;
use anyrig_provider_contract::{Keys, Machine, Order, Provider, Wishes};
use anyrig_types::server::Capacity;
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

/// The time that a test and the stand-in share.
#[derive(Clone)]
pub(crate) struct Hands(Arc<Mutex<Timestamp>>);

impl Hands {
    pub(crate) fn now_is(&self) -> Timestamp {
        self.now()
    }

    pub(crate) fn move_by(&self, time: SignedDuration) {
        *self.0.lock().expect("the clock") += time;
    }
}

#[async_trait]
impl Clock for Hands {
    fn now(&self) -> Timestamp {
        *self.0.lock().expect("the clock")
    }

    async fn sleep(&self, time: SignedDuration) {
        self.move_by(time);
        tokio::task::yield_now().await;
    }
}

pub(crate) struct Rig {
    pub(crate) stand_in: StandIn,
    pub(crate) hands: Hands,
    pub(crate) colab: Box<dyn Provider>,
    pub(crate) home: PathBuf,
    pub(crate) client: PathBuf,
    _dir: tempfile::TempDir,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let home = dir.path().join("home");
        Home::at(&home).expect("a home");
        let client = dir.path().join("client.json");
        StandIn::write_client(&client);
        let hands = Hands(Arc::new(Mutex::new(Timestamp::now())));
        let stand_in = StandIn::open(dir.path(), Box::new(hands.clone()));
        let colab = provider(&stand_in, &hands, &home, Some(client.clone()));
        Self {
            stand_in,
            hands,
            colab,
            home,
            client,
            _dir: dir,
        }
    }

    /// The same account, as the next command opens it.
    pub(crate) fn again(&self) -> Box<dyn Provider> {
        let client = Some(self.client.clone());
        provider(&self.stand_in, &self.hands, &self.home, client)
    }

    pub(crate) fn without_client(&self) -> Box<dyn Provider> {
        let client = Some(self.home.join("missing.json"));
        provider(&self.stand_in, &self.hands, &self.home, client)
    }

    pub(crate) fn order(&self, server_type: &str) -> Order {
        let now = self.hands.now();
        Order {
            tag: random::record_id(now).expect("an ID"),
            name: "trial".to_owned(),
            project: None,
            server_type: server_type.to_owned(),
            region: "colab".to_owned(),
            capacity: Capacity::OnDemand,
            end: now + SignedDuration::from_hours(2),
            keys: Keys {
                login: String::new(),
                host: String::new(),
            },
            boot: String::new(),
            wishes: Wishes::default(),
        }
    }

    /// What every program of this home knows about too many requests.
    pub(crate) fn manners(&self) -> Manners {
        manners(&self.home)
    }

    pub(crate) async fn start(&self, server_type: &str) -> Machine {
        let order = self.order(server_type);
        self.colab.start(&order).await.expect("started")
    }

    /// Everything that anyrig keeps, as one text.
    pub(crate) fn kept(&self) -> String {
        let files = fs::read_dir(self.home.join("locks")).expect("the notes");
        let text = |file: std::io::Result<fs::DirEntry>| {
            let path = file.expect("a note").path();
            let text = fs::read_to_string(&path).expect("read");
            format!("{} {text}\n", path.display())
        };
        files.map(text).collect()
    }
}

fn manners(home: &std::path::Path) -> Manners {
    let home = Home::at(home).expect("a home");
    Manners::of(&home, "google-colab", "colab")
}

fn provider(
    stand_in: &StandIn,
    hands: &Hands,
    home: &std::path::Path,
    client_file: Option<PathBuf>,
) -> Box<dyn Provider> {
    let opened = open(Settings {
        profile: "colab".to_owned(),
        client_file,
        programs: Programs {
            gcloud: Some(stand_in.gcloud()),
            colab: Some(stand_in.colab()),
        },
        place: Place::At(stand_in.address()),
        home: home.to_owned(),
        clock: Box::new(hands.clone()),
        manners: manners(home),
    });
    opened.unwrap_or_else(|why| panic!("{}", why.message))
}
