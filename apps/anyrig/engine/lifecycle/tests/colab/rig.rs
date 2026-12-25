//! A throwaway home with a stand-in for Google Colab beside it. The test, a program that it starts, the stand-in and
//! whatever runs in a session all go by one clock.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyrig_access::{
    Ends, Fetch, Host, LIMITS, Picked, Progress, Pulled, Pushed, Route, Target, Wanted,
};
use anyrig_base::{clock::Clock, files, home::Home, manners::Manners, node::Node, stop::Asked};
use anyrig_config::Config;
use anyrig_google_colab::{Colab, Programs, Settings};
use anyrig_google_colab_stand_in::{SharedClock, StandIn};
use anyrig_http::Place;
use anyrig_lifecycle::{Lifecycle, Look, Outcome, PATIENCE, Request, Started};
use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::{NodeId, RecordId},
    money::Usd,
    record::{Body, Record},
    server::{Capacity, Server},
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

pub(crate) const HOURS: i64 = 2;
const NAMES: &[&str] = &["google-colab"];
const CONFIG: &str =
    "[caps]\nday = 1000\n[accounts.lab]\nprovider = \"google-colab\"\nprofile = \"colab\"\n";

pub(crate) struct Rig {
    pub(crate) home: Home,
    pub(crate) store: Store,
    pub(crate) clock: SharedClock,
    pub(crate) colab: Colab,
    node: NodeId,
    pub(crate) config: Config,
    zone: TimeZone,
    /// The folder around the home, which the stand-in has too.
    folder: PathBuf,
    /// Not in a program that a test started.
    stand_in: Option<StandIn>,
    /// Goes last, because what runs in the sessions writes there.
    _dir: Option<tempfile::TempDir>,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let stand_in = StandIn::open_shared(dir.path());
        StandIn::write_client(&dir.path().join("client.json"));
        // Only the name of the folder is looked at. Nobody opens it, and the programs are the stand-in's.
        let own = std::env::home_dir().expect("a home folder");
        stand_in.takes_only_folder(own.join(".config/gcloud-colab"));
        let mut rig = Self::at(dir.path());
        rig.stand_in = Some(stand_in);
        rig._dir = Some(dir);
        rig
    }

    /// The rig in a folder that exists already, as the next command finds it.
    pub(crate) fn at(folder: &Path) -> Self {
        let home = Home::at(&folder.join("home")).expect("a home");
        files::write_private(&home.config(), CONFIG.as_bytes()).expect("written");
        let config = Config::read(&home.config(), NAMES).expect("a config");
        Self {
            store: Store::open(&home).expect("a database"),
            node: Node::load(&home).expect("a node").id,
            clock: SharedClock::at(folder),
            colab: colab(folder),
            config,
            zone: TimeZone::UTC,
            home,
            folder: folder.to_owned(),
            stand_in: None,
            _dir: None,
        }
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    pub(crate) fn google(&self) -> &StandIn {
        self.stand_in.as_ref().expect("only a child has none")
    }

    /// Everything of the engine as the next command opens it, which knows nothing that is not written down.
    pub(crate) fn forget(&mut self) {
        self.colab = colab(&self.folder);
    }

    pub(crate) fn life(&self) -> Lifecycle<'_> {
        Lifecycle {
            home: &self.home,
            store: &self.store,
            node: &self.node,
            config: &self.config,
            zone: &self.zone,
            clock: &self.clock,
            provider: &self.colab,
            patience: PATIENCE,
            limits: LIMITS,
            progress: &|_| {},
        }
    }

    pub(crate) async fn try_start(&self, server_type: &str) -> Result<Started, Refusal> {
        self.life().start(&request(server_type)).await
    }

    pub(crate) async fn start(&self, server_type: &str) -> RecordId {
        let started = self.try_start(server_type).await;
        started.expect("it starts").record.id
    }

    pub(crate) async fn recover(&self) -> Vec<Outcome> {
        let look = Look {
            answer: Duration::from_secs(30),
            without: &[],
        };
        let recovered = self.life().recover(look).await.expect("recovery runs");
        recovered.into_iter().map(|one| one.outcome).collect()
    }

    pub(crate) fn records(&self) -> Vec<Record> {
        let records = self.store.list(false).expect("read");
        assert_eq!(records.damaged, [], "all sound");
        records.sound
    }

    /// The servers of the records, oldest first.
    pub(crate) fn servers(&self) -> Vec<(RecordId, Server)> {
        let records = self.records();
        let servers = records.iter().filter_map(|record| {
            let server = record.server()?;
            Some((record.id.clone(), server.clone()))
        });
        servers.collect()
    }

    pub(crate) fn server(&self, id: &RecordId) -> Server {
        let mut servers = self.servers().into_iter();
        let its = servers.find(|(one, _)| one == id);
        its.expect("a server").1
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

    /// The one session that runs.
    pub(crate) fn session(&self) -> String {
        let sessions = self.google().sessions();
        assert_eq!(sessions.len(), 1, "{sessions:?}");
        sessions[0].clone()
    }

    /// Nothing runs, every record is closed, and nothing is left of it in the home.
    pub(crate) fn assert_settled(&self) {
        assert_eq!(self.google().sessions(), [] as [String; 0]);
        for record in self.records() {
            assert!(!record.is_open(), "{record:?} is still open");
        }
        assert_eq!(self.home.proofs().expect("read"), [], "a proof is left");
    }

    /// How often Google was asked for a new session.
    pub(crate) fn creates(&self) -> usize {
        self.google().count("runtimes.create")
    }

    pub(crate) fn end_time(&self, hours: i64) -> Timestamp {
        self.clock.now() + SignedDuration::from_hours(hours)
    }
}

/// Work on the one server.
impl Rig {
    async fn on<T>(&self, id: &RecordId, work: impl AsyncFnOnce(Host<'_>) -> T) -> T {
        let mut records = self.records().into_iter();
        let record = records.find(|one| one.id == *id).expect("a record");
        let host = Host {
            home: &self.home,
            store: &self.store,
            node: &self.node,
            clock: &self.clock,
            record: &record,
            limits: LIMITS,
            route: Route::rented(|| Ok(Box::new(colab(&self.folder)))),
        };
        work(host).await
    }

    /// Runs it, and gives its code with what it printed.
    pub(crate) async fn exec(
        &self,
        id: &RecordId,
        words: &[&str],
    ) -> Result<(u8, String), Refusal> {
        let command: Vec<OsString> = words.iter().map(OsString::from).collect();
        let ran = self.on(id, async |host| {
            let wanted = Wanted {
                command: &command,
                folder: None,
                samples: false,
                limit: None,
                container: None,
            };
            host.run(&wanted, Ends::default(), &Asked::default()).await
        });
        let ran = ran.await?;
        assert!(ran.is_whole);
        let out = fs::read_to_string(&ran.stdout).expect("kept");
        Ok((ran.exit_code, out))
    }

    pub(crate) async fn push(&self, id: &RecordId, from: &Path) -> Result<Pushed, Refusal> {
        let picked = Picked::of(from)?;
        let (progress, asked) = (Arc::new(Progress::default()), Asked::default());
        self.on(id, async |host| {
            host.push(&picked, Target::default(), &progress, &asked)
                .await
        })
        .await
    }

    pub(crate) async fn pull(
        &self,
        id: &RecordId,
        from: &str,
        to: &Path,
    ) -> Result<Pulled, Refusal> {
        let (progress, asked) = (Arc::new(Progress::default()), Asked::default());
        let fetch = Fetch {
            from: from.as_ref(),
            to: Some(to),
            is_save: false,
        };
        self.on(id, async |host| host.pull(fetch, &progress, &asked).await)
            .await
    }
}

impl Drop for Rig {
    /// No test may leave a session running, whether it looked or not.
    fn drop(&mut self) {
        if let Some(stand_in) = &self.stand_in
            && !std::thread::panicking()
        {
            assert_eq!(stand_in.sessions(), [] as [String; 0]);
        }
    }
}

fn colab(folder: &Path) -> Colab {
    let [gcloud, colab] = StandIn::programs_at(folder);
    Colab::new(Settings {
        profile: "colab".to_owned(),
        client_file: Some(folder.join("client.json")),
        programs: Programs {
            gcloud: Some(gcloud),
            colab: Some(colab),
        },
        place: Place::At(StandIn::at(folder)),
        home: folder.join("home"),
        clock: Box::new(SharedClock::at(folder)),
        manners: Manners::of(
            &Home::at(&folder.join("home")).expect("a home"),
            "google-colab",
            "colab",
        ),
    })
}

pub(crate) fn request(server_type: &str) -> Request {
    Request {
        name: "trial".to_owned(),
        description: String::new(),
        project: None,
        labels: BTreeMap::new(),
        profile: "colab".to_owned(),
        server_type: server_type.to_owned(),
        region: "colab".to_owned(),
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
