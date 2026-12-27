//! One computer for each test: a home, a user folder and an empty folder of releases of its own, so that no
//! test reaches the real ones or the network.

use std::{
    cell::Cell,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyrig_base::lock::Lock;
use anyrig_fake::{Doors, Fake};
use anyrig_types::{cause::Cause, record::Record};
use serde_json::{Value, json};

const SERVER: &str = include_str!("../../../../shared/types/tests/samples/server.json");

/// One account at the fake provider, which is the default one, and room for a few servers.
pub(crate) const CONFIG: &str = "\
[defaults]
account = \"work\"

[accounts.work]
provider = \"fake\"
profile = \"default\"
region = \"nowhere-1\"

[caps]
day = 10
";

/// The project in the folder where every command runs. Without it no program could start a server.
pub(crate) const PROJECT: &str = "name = \"weave\"\nproviders = [\"fake\"]\n";

/// Does what `env --default-signal=INT,HUP` and `env --ignore-signal=HUP` do on Linux, and becomes the program.
const TOLD: &str = "import os, signal, sys
how, names = sys.argv[1].split('=')
how = signal.SIG_DFL if how == '--default-signal' else signal.SIG_IGN
for name in names.split(','):
    signal.signal(getattr(signal, 'SIG' + name), how)
os.execv(sys.argv[2], sys.argv[2:])";

/// The most servers that run at once in a test.
const DOORS: usize = 6;

/// Far longer than anything here takes, so only a real hang ends there.
const LIMIT: Duration = Duration::from_secs(20);

thread_local! {
    static IS_WATCHED: Cell<bool> = const { Cell::new(false) };
}

/// Runs a test in which the background service runs beside every program.
pub(crate) fn watched<T>(test: impl FnOnce() -> T) -> T {
    IS_WATCHED.set(true);
    let done = test();
    IS_WATCHED.set(false);
    done
}

pub(crate) struct Computer {
    /// Answers ssh for its servers. It has to end before its folder goes.
    pub(crate) doors: Option<Doors>,
    /// The background service runs for as long as this is held, and not without it.
    pub(crate) tether: Option<Lock>,
    /// How many seconds the service stays without anything to watch.
    pub(crate) lingers: u32,
    pub(crate) dir: tempfile::TempDir,
    pub(crate) program: PathBuf,
    /// The ssh agent of the person. The one of whoever runs the tests is never asked.
    pub(crate) agent: Option<PathBuf>,
}

impl Computer {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir_in(anyrig_fake::temporary()).expect("a folder");
        for folder in ["user", "releases", "bin", "work"] {
            fs::create_dir(dir.path().join(folder)).expect("made");
        }
        let program = dir.path().join("bin/anyrig");
        copy(Path::new(env!("CARGO_BIN_EXE_anyrig")), &program);
        let tether = IS_WATCHED.get().then(|| {
            let lock = Lock::try_take(&dir.path().join("tether")).expect("it opens");
            lock.expect("nobody else has it")
        });
        Self {
            doors: None,
            tether,
            lingers: 60,
            dir,
            program,
            agent: None,
        }
    }

    /// One that can start servers and has the background service.
    pub(crate) fn watched() -> Self {
        watched(Self::ready)
    }

    /// The process IDs of its services, also of one that only starts another.
    #[cfg(not(target_os = "linux"))]
    pub(crate) fn services(&self) -> Vec<u32> {
        let mut ps = Command::new("ps");
        let all = ps.args(["-A", "-ww", "-o", "pid=,stat=,command="]).output();
        let all = String::from_utf8_lossy(&all.expect("ps starts").stdout).into_owned();
        // The system may name the folder of the test by its whole path.
        let whole = self.program.canonicalize().ok();
        let ours: Vec<_> = [Some(self.program.clone()), whole]
            .into_iter()
            .flatten()
            .map(|program| format!("{} service run", program.display()))
            .collect();
        let of_line = |line: &str| {
            let (id, rest) = line.trim_start().split_once(' ')?;
            let (state, words) = rest.trim_start().split_once(' ')?;
            let is_ours = ours.iter().any(|its| words.trim_start().starts_with(its));
            (is_ours && !state.starts_with('Z')).then(|| id.parse().ok())?
        };
        all.lines().filter_map(of_line).collect()
    }

    /// The process IDs of its services, also of one that only starts another.
    #[cfg(target_os = "linux")]
    pub(crate) fn services(&self) -> Vec<u32> {
        let mut found = Vec::new();
        for one in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let id = one
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok());
            let line = fs::read(one.path().join("cmdline")).unwrap_or_default();
            let mut words = line.split(|byte| *byte == 0);
            let is_ours = words.next() == Some(self.program.as_os_str().as_encoded_bytes())
                && words.next() == Some(b"service")
                && words.next() == Some(b"run");
            found.extend(id.filter(|_| is_ours));
        }
        found
    }

    /// One that can start servers at the fake provider.
    pub(crate) fn ready() -> Self {
        let mut computer = Self::new();
        write_config(&computer, CONFIG);
        computer.project(PROJECT);
        computer.answers_ssh();
        computer
    }

    /// The folder where every command runs.
    pub(crate) fn work(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    /// Writes the project file into that folder.
    pub(crate) fn project(&self, text: &str) {
        fs::write(self.work().join("anyrig.toml"), text).expect("written");
    }

    /// From now on ssh works on its servers.
    pub(crate) fn answers_ssh(&mut self) {
        self.result(&["status"]);
        self.doors = Some(self.cloud().answer_ssh(DOORS));
    }

    /// The fake cloud, as somebody sees it who does not go through anyrig.
    pub(crate) fn cloud(&self) -> Fake {
        Fake::at(&self.home())
    }

    /// Starts a server with this name and these words, and gives its ID.
    pub(crate) fn up(&self, name: &str, more: &[&str]) -> String {
        let words = ["up", "--type", "t3.small", "--name", name];
        let started = self.result(&[&words, more].concat());
        assert_eq!(started["outcome"], "started", "{started}");
        started["id"].as_str().expect("an ID").to_owned()
    }

    /// The few seconds are over in which an answer is good for the next one who asks.
    pub(crate) fn a_while_later(&self) {
        for file in fs::read_dir(self.home().join("answers")).expect("a folder") {
            let file = file.expect("a file").path();
            let mut kept: Value =
                serde_json::from_slice(&fs::read(&file).expect("read")).expect("JSON");
            let past = |at: &mut Value| *at = json!(at.as_u64().map_or(0, |at| at - 60_000));
            past(&mut kept["at"]);
            if kept["good"] != Value::Null {
                past(&mut kept["good"][0]);
            }
            fs::write(&file, kept.to_string()).expect("written");
        }
    }

    /// Breaks the server's record, as a fault on the disk would.
    pub(crate) fn damage(&self, id: &str) {
        let changed = rusqlite::Connection::open(self.home().join("anyrig.db"))
            .and_then(|its| its.execute("UPDATE records SET body = 'x' WHERE id = ?1", [id]))
            .expect("damaged");
        assert_eq!(changed, 1);
    }

    /// Runs with these words until it waits at the step.
    pub(crate) fn until(&self, step: &str, words: &[&str]) -> Paused {
        self.until_told("--default-signal=INT,HUP", step, words)
    }

    /// The same, for a program that was told about its signals by the one that starts it. A test that runs in
    /// the background of a shell would pass on that Ctrl+C is ignored.
    pub(crate) fn until_told(&self, signals: &str, step: &str, words: &[&str]) -> Paused {
        let mut paused = self.will_wait(signals, step, words);
        paused.arrives();
        paused
    }

    /// Runs with these words, and it waits once it comes to the step.
    pub(crate) fn will_wait(&self, signals: &str, step: &str, words: &[&str]) -> Paused {
        let folder = self.dir.path().join("steps");
        let _ = fs::create_dir(&folder);
        let reached = folder.join(format!("{step}.reached"));
        let go = folder.join(format!("{step}.go"));
        for old in [&reached, &go] {
            let _ = fs::remove_file(old);
        }
        let process = self
            .command_told(signals, words)
            .env("ANYRIG_STEP_FOLDER", &folder)
            .env("ANYRIG_STEP", step)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("it starts");
        Paused {
            process,
            reached,
            go,
        }
    }

    /// The program, told about its signals by the one that starts it.
    pub(crate) fn command_told(&self, signals: &str, words: &[&str]) -> Command {
        // Only the `env` of Linux can tell it, and it becomes the program. Elsewhere Python does the same.
        let command = if cfg!(target_os = "linux") {
            let mut env = Command::new("env");
            env.arg(signals).arg(&self.program);
            env
        } else {
            let mut python = Command::new("python3");
            python
                .args(["-I", "-S", "-c", TOLD, signals])
                .arg(&self.program);
            python
        };
        self.command_of(command, words)
    }

    /// The files of anyrig itself in which this text stands. The servers of the fake provider lie among them.
    pub(crate) fn files_with(&self, text: &str) -> Vec<PathBuf> {
        let mut found = holds(&self.home(), text);
        found.retain(|path| !path.starts_with(self.home().join("fake-doors")));
        found
    }

    pub(crate) fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    pub(crate) fn command(&self, words: &[&str]) -> Command {
        self.command_of(Command::new(&self.program), words)
    }

    fn command_of(&self, mut command: Command, words: &[&str]) -> Command {
        command
            .args(words)
            .current_dir(self.work())
            .env("HOME", self.dir.path().join("user"))
            .env("ANYRIG_HOME", self.home())
            .env("ANYRIG_RELEASES", self.dir.path().join("releases"))
            .env_remove("SSH_AUTH_SOCK")
            .envs(self.agent.iter().map(|agent| ("SSH_AUTH_SOCK", agent)))
            .stdin(Stdio::null());
        if self.tether.is_some() {
            command.env("ANYRIG_TEST_TETHER", self.dir.path().join("tether"));
            command.env("ANYRIG_TEST_LINGER", self.lingers.to_string());
        }
        command
    }

    pub(crate) fn run(&self, words: &[&str]) -> Output {
        self.command(words).output().expect("it starts")
    }

    /// Runs with `--json` and checks what every such answer promises.
    pub(crate) fn json(&self, words: &[&str]) -> (i32, Value) {
        let (code, answer) = self.json_of(&[words, &["--json"]].concat());
        assert_eq!(answer["ok"], code == 0);
        (code, answer)
    }

    /// The same for words that may end with a command for a server, whose code says nothing about anyrig.
    pub(crate) fn json_of(&self, words: &[&str]) -> (i32, Value) {
        let (first, rest) = words.split_first().expect("a command");
        let output = if words.contains(&"--json") {
            self.run(words)
        } else {
            self.run(&[&[*first, "--json"], rest].concat())
        };
        assert_eq!(
            text(&output.stderr),
            "",
            "{words:?} says nothing beside its answer"
        );
        let answer: Value =
            serde_json::from_slice(&output.stdout).expect("one JSON answer and nothing else");
        assert_eq!(answer["schema"], 2);
        (output.status.code().expect("an exit code"), answer)
    }

    pub(crate) fn result(&self, words: &[&str]) -> Value {
        let (code, mut answer) = self.json(words);
        assert_eq!(code, 0, "{answer}");
        answer["result"].take()
    }

    pub(crate) fn result_of(&self, words: &[&str]) -> Value {
        let (code, mut answer) = self.json_of(words);
        assert_eq!(code, 0, "{answer}");
        answer["result"].take()
    }

    /// Checks that it is refused for this reason, in JSON and in words.
    pub(crate) fn refused(&self, words: &[&str], cause: Cause) -> Value {
        let (code, mut answer) = self.json(words);
        assert_eq!(code, i32::from(cause.exit_code()), "{answer}");
        assert_eq!(answer["error"]["cause"], cause.name());
        let output = self.run(words);
        assert_eq!(output.status.code(), Some(code));
        assert_eq!(text(&output.stdout), "", "a refusal is no answer");
        assert!(!output.stderr.is_empty());
        answer["error"].take()
    }

    /// Changes the database behind anyrig's back.
    pub(crate) fn database(&self, change: impl FnOnce(&rusqlite::Connection)) {
        self.result(&["status"]);
        change(&rusqlite::Connection::open(self.home().join("anyrig.db")).expect("it opens"));
    }

    /// Writes the record of a server that still runs.
    pub(crate) fn open_server(&self) -> String {
        let mut sample: Value = serde_json::from_str(SERVER).expect("JSON");
        sample["body"]["state"] = json!("proved");
        sample["body"]["gone_at"] = Value::Null;
        let record: Record = serde_json::from_value(sample).expect("a record");
        assert!(record.is_open());
        self.result(&["status"]);
        let home = anyrig_base::home::Home::at(&self.home()).expect("a home");
        let store = anyrig_store::Store::open(&home).expect("a database");
        store.write(|write| write.put(&record)).expect("written");
        record.id.to_string()
    }
}

impl Drop for Computer {
    /// Its folder goes only once no service uses it any more, and a service that stays fails the test.
    fn drop(&mut self) {
        if self.tether.take().is_none() {
            return;
        }
        let end = Instant::now() + LIMIT;
        while !self.services().is_empty() {
            if Instant::now() > end {
                assert!(thread::panicking(), "a service outlived its test");
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}

/// Every file below this folder in which the text stands.
pub(crate) fn holds(folder: &Path, text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for one in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (path, kind) = (one.path(), one.file_type().expect("a kind"));
        if kind.is_dir() {
            found.extend(holds(&path, text));
        } else if kind.is_file() {
            let bytes = fs::read(&path).unwrap_or_default();
            let mut parts = bytes.windows(text.len());
            if parts.any(|part| part == text.as_bytes()) {
                found.push(path);
            }
        }
    }
    found
}

pub(crate) fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("text")
}

/// A program that waits at a step.
pub(crate) struct Paused {
    pub(crate) process: Child,
    reached: PathBuf,
    go: PathBuf,
}

impl Paused {
    /// Waits until it is at its step.
    #[track_caller]
    pub(crate) fn arrives(&mut self) {
        let step = self.reached.display().to_string();
        wait(&step, || {
            let ended = self.process.try_wait().expect("asked");
            assert_eq!(ended, None, "it ended and never reached {step}");
            self.reached.exists().then_some(())
        });
    }

    pub(crate) fn go(&self) {
        fs::write(&self.go, "").expect("written");
    }

    /// Lets it go on, and gives what it said.
    pub(crate) fn finish(mut self) -> Output {
        self.go();
        wait("its end", || self.process.try_wait().expect("asked"));
        self.said()
    }

    /// Waits until it ends by itself, still at the step.
    pub(crate) fn ends(mut self) -> (ExitStatus, Output) {
        let status = wait("its end", || self.process.try_wait().expect("asked"));
        (status, self.said())
    }

    fn said(mut self) -> Output {
        use std::io::Read;
        let mut output = Output {
            status: self.process.wait().expect("it ended"),
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        let mut out = self.process.stdout.take().expect("piped");
        let mut err = self.process.stderr.take().expect("piped");
        out.read_to_end(&mut output.stdout).expect("read");
        err.read_to_end(&mut output.stderr).expect("read");
        output
    }
}

impl Drop for Paused {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Does the same with each of these, four at a time, because a test that kills a program at each of its steps spends
/// nearly all of its time waiting.
#[cfg(target_os = "linux")]
pub(crate) fn with_each<T: Sync>(all: &[T], work: impl Fn(&T) + Sync) {
    for some in all.chunks(4) {
        thread::scope(|scope| {
            for one in some {
                scope.spawn(|| work(one));
            }
        });
    }
}

/// Looks again and again until there is something.
#[track_caller]
pub(crate) fn wait<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + LIMIT;
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < end, "{what} never came");
        thread::sleep(Duration::from_millis(2));
    }
}

pub(crate) fn write_config(computer: &Computer, content: &str) {
    computer.result(&["status"]);
    let path = computer.home().join("config.toml");
    fs::write(&path, content).expect("written");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod");
}

/// Copies a program that will be started, in a process of its own. A program that this process still held
/// open for writing, in a child that another test is just starting, could not be started.
pub(crate) fn copy(from: &Path, to: &Path) {
    assert!(
        Command::new("cp")
            .arg(from)
            .arg(to)
            .status()
            .expect("cp starts")
            .success()
    );
}

/// What an update does: a new file takes the program's name.
pub(crate) fn replace(program: &Path) {
    let new = program.with_file_name("new");
    copy(program, &new);
    fs::rename(new, program).expect("replaced");
}
