//! A stand-in for Google Colab on this computer, for tests only. It answers as Google documents its API, and its
//! sessions run real Python in a folder of the test, so that the programs inside a session are tested too.
//!
//! It answers wrongly when a test says so. It takes only tokens that it gave out itself, so a request with a
//! real login would be refused, and it would never leave this computer.

mod account;
mod answer;
mod clock;
mod google;
mod operations;
mod session;
mod set;
mod units;
mod wire;

use std::{
    collections::HashMap,
    fs,
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use anyrig_base::clock::Clock;
use serde_json::Value;

use account::Account;
pub use account::{CLIENT, CLIENT_SECRET, Login};
pub use clock::SharedClock;
use operations::Operation;
pub use operations::Start;
use session::{
    Session, Spec,
    machine::{Ground, Machine, write_program},
};
pub use session::{machine::Gpu, socket::Trouble};
use units::Units;
pub use wire::Asked;

/// Where a stand-in answers, in a file in its folder, so that another program of the test finds it too.
const PLACE: &str = "google-colab-stand-in";
/// The folder there with what stands in for Google's own programs.
const PROGRAMS: &str = "programs";

/// What goes wrong with an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The request is carried out, and only the first part of the answer arrives.
    Cut,
    /// The request is carried out, and nothing arrives.
    Silent,
    /// Nothing happens, and nothing arrives.
    Lost,
    /// The answer takes this long.
    Late(Duration),
    /// The request is carried out, and this comes instead of the answer.
    Garbage(&'static str),
    /// It is refused, and nothing happens. The word is Google's, such as `PERMISSION_DENIED`.
    Refuse {
        status: u16,
        word: &'static str,
        reason: Option<&'static str>,
        message: &'static str,
    },
}

/// The points that Google documents nowhere, so that a test runs with both answers.
#[derive(Clone, Copy, Debug, Default)]
struct Switches {
    /// The end from inside works only in a kernel.
    unassign_needs_kernel: bool,
    /// A new session has no function for its own end.
    lacks_unassign: bool,
    hides_operations: bool,
    programs_die_with_kernel: bool,
    ignores_ranges: bool,
    /// `colab` prints a word about itself between its lines.
    notice: bool,
}

struct State {
    clock: Arc<dyn Clock>,
    /// Where that clock stands, when other programs of the test go by it too.
    clock_file: Option<PathBuf>,
    address: SocketAddr,
    folder: PathBuf,
    python: PathBuf,
    /// The folder that gcloud has to be asked for, once a test named it.
    config: Option<String>,
    account: Account,
    units: Units,
    /// Units an hour by accelerator, where a test wants other ones.
    uses: HashMap<String, f64>,
    switches: Switches,
    faults: Vec<(String, Fault)>,
    starts: Vec<Start>,
    troubles: Vec<Trouble>,
    gpus: Vec<Gpu>,
    cold: Duration,
    asked: Vec<Asked>,
    operations: Vec<Operation>,
    sessions: Vec<Session>,
    /// How many more lists still show these sessions, although they ended.
    lingering: (u32, Vec<Value>),
    /// How many entries fit on a page.
    page: usize,
    count: u64,
}

pub struct StandIn {
    address: SocketAddr,
    is_open: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
    programs: PathBuf,
}

impl StandIn {
    /// Answers until the test ends, for this program and for each one that it starts. Everything lies in
    /// `folder`, which belongs to the test. `clock` is the one that the provider goes by.
    pub fn open(folder: &Path, clock: Box<dyn Clock>) -> Self {
        Self::begin(folder, clock, None)
    }

    /// The same for a test in which other programs and the sessions themselves go by the clock too. It is the
    /// [`SharedClock`] of this folder.
    pub fn open_shared(folder: &Path) -> Self {
        let clock = SharedClock::at(folder);
        let file = clock.file().to_owned();
        Self::begin(folder, Box::new(clock), Some(file))
    }

    fn begin(folder: &Path, clock: Box<dyn Clock>, clock_file: Option<PathBuf>) -> Self {
        let clock: Arc<dyn Clock> = Arc::from(clock);
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = listener.local_addr().expect("its address");
        let python = python();
        let programs = folder.join(PROGRAMS);
        fs::create_dir_all(&programs).expect("a folder for the programs");
        let text = include_str!("program.py").replace("ADDRESS", &address.to_string());
        for name in ["gcloud", "colab"] {
            write_program(&programs.join(name), &python, &text).expect("written");
        }
        fs::write(folder.join(PLACE), address.to_string()).expect("written");
        let state = Arc::new(Mutex::new(State {
            address,
            folder: folder.join("sessions"),
            python,
            config: None,
            account: Account::new(),
            units: Units::new(100.0, clock.now()),
            clock,
            clock_file,
            uses: HashMap::new(),
            switches: Switches::default(),
            faults: Vec::new(),
            starts: Vec::new(),
            troubles: Vec::new(),
            gpus: Vec::new(),
            cold: Duration::ZERO,
            asked: Vec::new(),
            operations: Vec::new(),
            sessions: Vec::new(),
            lingering: (0, Vec::new()),
            page: 1,
            count: 0,
        }));
        let is_open = Arc::new(AtomicBool::new(true));
        let (all, goes_on) = (state.clone(), is_open.clone());
        thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                if !goes_on.load(Ordering::Acquire) {
                    break;
                }
                let state = all.clone();
                thread::spawn(move || answer::serve(&state, stream));
            }
        });
        Self {
            address,
            is_open,
            state,
            programs,
        }
    }

    /// The stand-in that somebody opened with this folder, for another program of the same test.
    pub fn at(folder: &Path) -> SocketAddr {
        let place = fs::read_to_string(folder.join(PLACE)).expect("a stand-in is open");
        place.parse().expect("an address")
    }

    pub fn is_at(folder: &Path) -> bool {
        folder.join(PLACE).exists()
    }

    /// Where its `gcloud` and its `colab` lie, for another program of the same test.
    pub fn programs_at(folder: &Path) -> [PathBuf; 2] {
        ["gcloud", "colab"].map(|name| folder.join(PROGRAMS).join(name))
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Stands in for Google's own program that holds the login.
    pub fn gcloud(&self) -> PathBuf {
        self.programs.join("gcloud")
    }

    /// Stands in for Google's own program that reads the balance.
    pub fn colab(&self) -> PathBuf {
        self.programs.join("colab")
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }
}

impl Drop for StandIn {
    /// Ends everything that runs in the sessions. A request that nobody here knows fails the test, because
    /// Google would not know it either.
    fn drop(&mut self) {
        self.is_open.store(false, Ordering::Release);
        // One more connection, so that the thread that waits for one sees it.
        let _ = TcpStream::connect(self.address);
        let mut state = self.state();
        state.sessions.iter_mut().for_each(Session::end);
        state.sessions.clear();
        let unknown = state.asked.iter().filter(|asked| asked.action.is_empty());
        let unknown: Vec<_> = unknown
            .map(|asked| format!("{} {}{}", asked.method, asked.host, asked.path))
            .collect();
        drop(state);
        if !thread::panicking() {
            assert!(
                unknown.is_empty(),
                "Google has no such addresses: {unknown:?}"
            );
        }
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The interpreter itself and not a script that looks for one, because a session has no settings for that.
fn python() -> PathBuf {
    let asked = Command::new("python3")
        .args(["-I", "-c", "import sys; print(sys.executable)"])
        .output();
    let path = asked
        .ok()
        .and_then(|said| String::from_utf8(said.stdout).ok());
    let path = path.map(|path| PathBuf::from(path.trim()));
    path.filter(|path| path.is_absolute())
        .expect("the stand-in for Google Colab needs python3 on this computer")
}

impl State {
    fn next_trouble(&mut self) -> Option<Trouble> {
        (!self.troubles.is_empty()).then(|| self.troubles.remove(0))
    }

    /// The units an hour of all sessions together.
    fn rate(&self) -> f64 {
        self.sessions
            .iter()
            .map(|session| session.units_an_hour)
            .sum()
    }

    fn begin(&mut self, id: String, spec: Spec) {
        self.count += 1;
        let gpu = match self.gpus.is_empty() {
            true => spec.gpu(),
            false => Some(self.gpus.remove(0)),
        };
        let machine = Machine::new(
            &self.folder.join(format!("{}-{id}", self.count)),
            &Ground {
                python: &self.python,
                address: self.address,
                clock: self.clock_file.as_deref(),
                has_unassign: !self.switches.lacks_unassign,
            },
            gpu.as_ref(),
        );
        let machine = machine.expect("a folder for a session");
        let cold = std::mem::take(&mut self.cold);
        let mut session = Session::new(id, spec, machine, cold);
        if let Some(units) = self.uses.get(session.spec.kind()) {
            session.units_an_hour = *units;
        }
        self.sessions.push(session);
    }

    /// Ends a session and everything in it. False when there is none.
    fn end(&mut self, id: &str) -> bool {
        // What it used until now counts, and nothing after that.
        self.settle();
        let Some(at) = self.sessions.iter().position(|session| session.id == id) else {
            return false;
        };
        let mut session = self.sessions.remove(at);
        self.lingering.1.push(session.short());
        session.end();
        true
    }
}
