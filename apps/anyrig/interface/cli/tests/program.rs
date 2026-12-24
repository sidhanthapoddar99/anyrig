//! The real program, started as a person or a script starts it. Each test has a home, a user folder and
//! an empty folder of releases of its own, so none reaches the real ones or the network.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Output, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use anyrig_types::{cause::Cause, record::Record};
use serde_json::{Value, json};

const VERSION: &str = include_str!("../../../VERSION").trim_ascii();
const SERVER: &str = include_str!("../../../shared/types/tests/samples/server.json");

struct Computer {
    dir: tempfile::TempDir,
    program: PathBuf,
}

impl Computer {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        for folder in ["user", "releases", "bin"] {
            fs::create_dir(dir.path().join(folder)).expect("made");
        }
        let program = dir.path().join("bin/anyrig");
        copy(Path::new(env!("CARGO_BIN_EXE_anyrig")), &program);
        Self { dir, program }
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    fn command(&self, words: &[&str]) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(words)
            .env("HOME", self.dir.path().join("user"))
            .env("ANYRIG_HOME", self.home())
            .env("ANYRIG_RELEASES", self.dir.path().join("releases"))
            .stdin(Stdio::null());
        command
    }

    fn run(&self, words: &[&str]) -> Output {
        self.command(words).output().expect("it starts")
    }

    /// Runs with `--json` and checks what every such answer promises.
    fn json(&self, words: &[&str]) -> (i32, Value) {
        let output = self.run(&[words, &["--json"]].concat());
        assert_eq!(
            text(&output.stderr),
            "",
            "{words:?} says nothing beside its answer"
        );
        let answer: Value =
            serde_json::from_slice(&output.stdout).expect("one JSON answer and nothing else");
        assert_eq!(answer["schema"], 1);
        assert_eq!(answer["ok"], output.status.success());
        (output.status.code().expect("an exit code"), answer)
    }

    fn result(&self, words: &[&str]) -> Value {
        let (code, mut answer) = self.json(words);
        assert_eq!(code, 0, "{answer}");
        answer["result"].take()
    }

    /// Checks that it is refused for this reason, in JSON and in words.
    fn refused(&self, words: &[&str], cause: Cause) -> Value {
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
    fn database(&self, change: impl FnOnce(&rusqlite::Connection)) {
        self.result(&["status"]);
        change(&rusqlite::Connection::open(self.home().join("anyrig.db")).expect("it opens"));
    }

    /// Writes the record of a server that still runs.
    fn open_server(&self) -> String {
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

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("text")
}

#[test]
fn says_its_version_exactly() {
    let computer = Computer::new();
    for words in [["--version"], ["-V"]] {
        assert_eq!(
            text(&computer.run(&words).stdout),
            format!("anyrig {VERSION}\n")
        );
    }
    let version = computer.result(&["--version"]);
    assert_eq!(
        version,
        json!({"name": "anyrig", "version": VERSION, "schema_min": 1, "schema_max": 1})
    );
    assert!(
        !computer.home().exists(),
        "asking for the version makes nothing"
    );
}

#[test]
fn the_home_moves_and_the_users_own_one_stays_untouched() {
    let computer = Computer::new();
    let status = computer.result(&["status"]);
    assert_eq!(status["home"], json!(computer.home()));
    assert_eq!(status["open_servers"], 0);
    assert_eq!(status["problems"], json!([]));
    assert!(status["node"].as_str().expect("an ID").starts_with("node_"));
    assert_eq!(
        computer.result(&["status"])["node"],
        status["node"],
        "the identity stays"
    );
    let user = computer.dir.path().join("user");
    assert_eq!(
        fs::read_dir(&user).expect("it exists").count(),
        0,
        "nothing is written beside ANYRIG_HOME"
    );

    let output = computer
        .command(&["status", "--json"])
        .env_remove("ANYRIG_HOME")
        .output()
        .expect("it starts");
    assert!(output.status.success());
    assert!(
        user.join(".anyrig/anyrig.db").exists(),
        "without the variable the home is ~/.anyrig"
    );
}

#[test]
fn each_refusal_has_its_own_name_and_exit_code() {
    let computer = Computer::new();
    computer.refused(&[], Cause::Usage);
    computer.refused(&["satus"], Cause::Usage);
    computer.refused(&["update", "--pin", "new"], Cause::Usage);

    computer.result(&["status"]);
    let chmod = |mode| {
        fs::set_permissions(computer.home(), fs::Permissions::from_mode(mode)).expect("chmod")
    };
    chmod(0o755);
    let error = computer.refused(&["status"], Cause::Home);
    assert_eq!(
        error["fix"],
        format!("chmod 700 {}", computer.home().display())
    );
    chmod(0o700);

    computer.database(|database| {
        database
            .pragma_update(None, "user_version", 999)
            .expect("raised")
    });
    computer.refused(&["status"], Cause::DatabaseNewer);
    computer.refused(&["uninstall"], Cause::DatabaseNewer);
    // The way out of a newer database is an update, so that must not need the database.
    assert_eq!(
        computer.result(&["update", "--pin", VERSION])["pinned"],
        true
    );
    fs::write(
        computer.home().join("anyrig.db"),
        "no database at all, only text",
    )
    .expect("written");
    computer.refused(&["status"], Cause::Database);
}

#[test]
fn a_config_error_names_its_line_and_never_hides_an_open_server() {
    let computer = Computer::new();
    let id = computer.open_server();
    write_config(&computer, "[caps]\nday = 5\ndya = 50\n");
    let error = computer.refused(&["config", "show"], Cause::Config);
    assert!(
        error["message"]
            .as_str()
            .expect("text")
            .contains("config.toml:3"),
        "{error}"
    );
    let status = computer.result(&["status"]);
    assert_eq!(status["open_servers"], 1);
    assert_eq!(status["problems"][0]["cause"], "config");

    computer.database(|database| {
        database
            .execute("UPDATE records SET body = 'x' WHERE id = ?1", [&id])
            .expect("damaged");
    });
    let status = computer.result(&["status"]);
    assert_eq!(status["open_servers"], 1, "a damaged record still counts");
    assert_eq!(status["problems"][1]["cause"], "record-damaged");

    // A command is no server, so its record counts as none.
    computer.database(|database| {
        database
            .execute("UPDATE records SET kind = 'run' WHERE id = ?1", [&id])
            .expect("changed");
    });
    assert_eq!(computer.result(&["status"])["open_servers"], 0);
}

#[test]
fn shows_each_setting_and_where_it_came_from() {
    let computer = Computer::new();
    write_config(&computer, "[caps]\nday = 5\n");
    let shown = computer.result(&["config", "show"]);
    let find = |key: &str| {
        let all = shown["settings"].as_array().expect("a list");
        all.iter()
            .find(|setting| setting["key"] == key)
            .expect("it is shown")
            .clone()
    };
    assert_eq!(find("caps.day")["line"], 2);
    assert_eq!(
        find("update.look"),
        json!({"key": "update.look", "value": true, "line": null, "money": false})
    );
    assert_eq!(find("caps.day")["money"], true);
    let text = computer.command(&["config", "show"]).output().expect("run");
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(text.contains("$5.00  (line 2)"), "{text}");
}

#[test]
fn the_terminal_ui_needs_a_terminal_and_a_page_that_exists() {
    let computer = Computer::new();
    computer.refused(&[], Cause::Usage);
    computer.refused(&["tui", "nothing"], Cause::Usage);
}

#[test]
fn a_pin_is_kept_only_when_the_version_exists() {
    let computer = Computer::new();
    computer.refused(&["update", "--pin", "9.9.9"], Cause::Update);
    computer.refused(&["update"], Cause::Update);
    let pinned = json!({"version": VERSION, "from": null, "pinned": true});
    assert_eq!(computer.result(&["update", "--pin", VERSION]), pinned);
    computer.refused(&["update", "--pin", "9.9.9"], Cause::Update);
    assert_eq!(
        computer.result(&["update"]),
        pinned,
        "the old pin is still there"
    );
    // There is nothing to update to here, and it is unpinned all the same.
    computer.refused(&["update", "--unpin"], Cause::Update);
    computer.refused(&["update"], Cause::Update);
}

#[test]
fn an_uninstall_keeps_the_home_and_refuses_while_a_server_runs() {
    let computer = Computer::new();
    let id = computer.open_server();
    for words in [&["uninstall"][..], &["uninstall", "--purge"]] {
        let error = computer.refused(words, Cause::ServersRunning);
        assert!(error["message"].as_str().expect("text").contains(&id));
    }
    assert!(computer.program.exists());
    computer.database(|database| {
        database
            .execute("UPDATE records SET open = 0", [])
            .expect("closed");
    });
    let program = fs::canonicalize(&computer.program).expect("it is there");
    let gone = computer.result(&["uninstall"]);
    assert_eq!(gone, json!({"program": program, "kept": [computer.home()]}));
    assert!(!computer.program.exists());
    assert!(computer.home().join("anyrig.db").exists());
}

#[test]
fn an_uninstall_finds_a_server_by_its_proof_when_the_database_is_gone() {
    let computer = Computer::new();
    let id = computer.open_server();
    let proof = computer.home().join("servers").join(format!("{id}.json"));
    fs::write(&proof, "{}").expect("written");
    for name in ["anyrig.db", "anyrig.db-wal", "anyrig.db-shm"] {
        let _ = fs::remove_file(computer.home().join(name));
    }
    for words in [&["uninstall"][..], &["uninstall", "--purge"]] {
        let error = computer.refused(words, Cause::ServersRunning);
        assert!(error["message"].as_str().expect("text").contains(&id));
        assert!(computer.program.exists() && proof.exists());
    }
}

#[test]
fn a_purge_takes_the_home_too_and_a_missing_home_is_not_made() {
    let computer = Computer::new();
    computer.result(&["status"]);
    assert_eq!(
        computer.result(&["uninstall", "--purge"])["kept"],
        json!([])
    );
    assert!(!computer.home().exists());

    let computer = Computer::new();
    computer.result(&["uninstall"]);
    assert!(!computer.home().exists());
}

fn write_config(computer: &Computer, content: &str) {
    computer.result(&["status"]);
    let path = computer.home().join("config.toml");
    fs::write(&path, content).expect("written");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod");
}

/// A running service, stopped at the end of the test whatever happens.
struct Service {
    process: Child,
    lines: BufReader<ChildStdout>,
}

impl Service {
    fn start(computer: &Computer) -> Self {
        Self::start_at(computer, 0)
    }

    fn start_at(computer: &Computer, port: u16) -> Self {
        let mut process = computer
            .command(&["serve", "--json", "--port", &port.to_string()])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("it starts");
        let lines = BufReader::new(process.stdout.take().expect("its output"));
        Self { process, lines }
    }

    /// Waits until it says where it answers.
    fn port(&mut self) -> u16 {
        self.ready().0
    }

    /// The same, with the key of the link when there is one.
    fn ready(&mut self) -> (u16, Option<String>) {
        let mut line = String::new();
        self.lines.read_line(&mut line).expect("a line");
        let answer: Value = serde_json::from_str(&line).expect("JSON");
        let port = answer["result"]["port"]
            .as_u64()
            .and_then(|port| u16::try_from(port).ok())
            .expect("a port");
        let link = answer["result"]["link"].as_str();
        let key = link.map(|link| link.split_once("#key=").expect("a key").1.to_owned());
        (port, key)
    }

    fn signal(&self, signal: rustix::process::Signal) {
        let process = rustix::process::Pid::from_child(&self.process);
        rustix::process::kill_process(process, signal).expect("told");
    }

    /// How long it takes to end. It has to end well.
    fn ends(&mut self) -> Duration {
        let from = Instant::now();
        while from.elapsed() < Duration::from_secs(20) {
            if let Some(status) = self.process.try_wait().expect("asked") {
                assert!(status.success(), "{status}");
                return from.elapsed();
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("it goes on");
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn get(port: u16, path: &str) -> String {
    send(port, &format!("GET {path}"), "", "")
}

fn send(port: u16, what: &str, token: &str, body: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("it answers");
    write!(
        stream,
        "{what} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\
         Authorization: Bearer {token}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .expect("asked");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("an answer");
    answer
}

/// Trades the key of the link for a token.
fn sign_in(port: u16, key: &str) -> String {
    let body = json!({ "key": key }).to_string();
    let answer = send(port, "POST /api/sign-in", "", &body);
    let (_, body) = answer.split_once("\r\n\r\n").expect("a body");
    let answer: Value = serde_json::from_str(body).expect("JSON");
    answer["result"]["token"]
        .as_str()
        .expect("a token")
        .to_owned()
}

/// What the numbers of this person are answered with: 200 with a good token and 401 without.
fn numbers(port: u16, token: &str) -> u16 {
    let answer = send(port, "GET /api/snapshot", token, "");
    let status = answer.split(' ').nth(1).and_then(|code| code.parse().ok());
    status.expect("a status")
}

/// Opens a connection that never says all it began to say.
fn half_a_request(port: u16) -> TcpStream {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("it answers");
    write!(stream, "GET /api/version HTTP/1.1\r\nHost: ").expect("half asked");
    // An answer to somebody else proves that the service has taken this one in too.
    get(port, "/api/version");
    stream
}

#[test]
fn serves_until_it_is_told_to_stop() {
    let computer = Computer::new();
    let mut service = Service::start(&computer);
    let port = service.port();
    assert!(get(port, "/api/version").contains(&format!(r#""version":"{VERSION}""#)));
    computer.refused(&["serve", "--port", &port.to_string()], Cause::Usage);
    service.signal(rustix::process::Signal::TERM);
    service.ends();
}

#[test]
fn a_token_is_worth_nothing_once_its_service_has_stopped() {
    let computer = Computer::new();
    let mut service = Service::start(&computer);
    let (port, key) = service.ready();
    let token = sign_in(port, &key.expect("a link"));
    assert_eq!(numbers(port, &token), 200);
    service.signal(rustix::process::Signal::TERM);
    service.ends();
    let mut next = Service::start_at(&computer, port);
    assert!(next.ready().1.is_some(), "a new link");
    assert_eq!(numbers(port, &token), 401);
}

#[test]
fn half_a_request_holds_no_stop_up() {
    let computer = Computer::new();
    let mut service = Service::start(&computer);
    let held = half_a_request(service.port());
    service.signal(rustix::process::Signal::TERM);
    let took = service.ends();
    assert!(took > Duration::from_secs(2), "an answer gets some time");
    assert!(took < Duration::from_secs(10), "{took:?}");
    drop(held);

    // Asking again ends it at once.
    let mut service = Service::start(&computer);
    let held = half_a_request(service.port());
    service.signal(rustix::process::Signal::INT);
    thread::sleep(Duration::from_millis(300));
    service.signal(rustix::process::Signal::INT);
    let took = service.ends();
    assert!(took < Duration::from_secs(2), "{took:?}");
    drop(held);
}

#[test]
fn a_running_service_goes_on_as_the_new_program_on_the_same_port() {
    let computer = Computer::new();
    let mut service = Service::start(&computer);
    let port = service.port();
    replace(&computer.program);
    assert_eq!(service.port(), port);
    assert!(get(port, "/api/version").starts_with("HTTP/1.1 200"));
    assert!(
        service.process.try_wait().expect("asked").is_none(),
        "it is still the same process"
    );
}

/// The two things that another user of the computer could try while an update restarts the service.
#[test]
fn a_restart_keeps_the_open_page_and_never_lets_go_of_the_port() {
    let computer = Computer::new();
    let mut service = Service::start(&computer);
    let (port, key) = service.ready();
    let is_over = AtomicBool::new(false);
    let held = half_a_request(port);
    thread::scope(|scope| {
        let got_it = scope.spawn(|| {
            let mut tries = 0;
            while !is_over.load(Ordering::Relaxed) {
                if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
                    return Err(tries);
                }
                tries += 1;
            }
            Ok(tries)
        });
        // Nobody used the link yet, so the new program prints another one.
        let from = Instant::now();
        replace(&computer.program);
        let (same, new) = service.ready();
        assert_eq!(same, port);
        let took = from.elapsed();
        assert!(
            took < Duration::from_secs(20),
            "{took:?} with half a request open"
        );
        let new = new.expect("a new link");
        assert_ne!(Some(&new), key.as_ref());
        let token = sign_in(port, &new);

        // Now a page is open, and it goes on.
        replace(&computer.program);
        assert_eq!(service.ready(), (port, None));
        assert_eq!(numbers(port, &token), 200);
        is_over.store(true, Ordering::Relaxed);
        let tries = got_it.join().expect("it looked");
        assert!(tries.is_ok_and(|tries| tries > 100), "{tries:?}");
    });
    drop(held);
    let left = fs::read_dir(computer.home()).expect("a home");
    let names: Vec<_> = left.map(|one| one.expect("read").file_name()).collect();
    assert!(
        !names
            .iter()
            .any(|name| name.to_string_lossy().contains("sign-in")),
        "{names:?}"
    );
}

/// Copies a program that will be started, in a process of its own. A program that this process still held
/// open for writing, in a child that another test is just starting, could not be started.
fn copy(from: &Path, to: &Path) {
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
fn replace(program: &Path) {
    let new = program.with_file_name("new");
    copy(program, &new);
    fs::rename(new, program).expect("replaced");
}
