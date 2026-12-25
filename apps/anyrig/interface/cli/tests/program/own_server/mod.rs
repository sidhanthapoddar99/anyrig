//! One of the person's own servers from beginning to end, as a person and a program use it. It is this computer, behind
//! the system's own `sshd`, with a home of its own.

mod asked;
mod broken_off;
mod jobs;
mod limits;
mod money;
mod usage;
mod wrong;

use std::{
    fs,
    ops::Deref,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use anyrig_fake::{OwnServers, Setup};
use anyrig_types::cause::Cause;
use serde_json::{Value, json};

use crate::computer::{Computer, wait};

/// A computer whose person has two servers of their own. Nothing is in anyrig yet.
struct Person {
    /// Ends before the folder goes.
    servers: OwnServers,
    computer: Computer,
}

impl Deref for Person {
    type Target = Computer;

    fn deref(&self) -> &Computer {
        &self.computer
    }
}

impl Person {
    fn new() -> Self {
        Self::on(Computer::ready())
    }

    fn on(computer: Computer) -> Self {
        Self {
            servers: OwnServers::new(computer.dir.path(), 2),
            computer,
        }
    }

    /// One whose first server is in anyrig, as `homelab`.
    fn with_a_server() -> Self {
        let person = Self::new();
        person.adds("homelab", 0, &[]);
        person
    }

    /// The words that add the server with this number, as a program does it.
    fn words(&self, name: &str, at: usize) -> Vec<String> {
        let login = self.servers.login().display().to_string();
        let its = [
            "server",
            "add",
            name,
            &self.servers.ssh(at),
            "--key",
            &login,
        ];
        let its = its.into_iter().map(str::to_owned);
        its.chain(["--host-key".to_owned(), self.servers.fingerprint(at)])
            .collect()
    }

    fn adds(&self, name: &str, at: usize, more: &[&str]) -> Value {
        let words = self.words(name, at);
        let words: Vec<_> = words
            .iter()
            .map(String::as_str)
            .chain(more.iter().copied())
            .collect();
        let mut owned = self.result(&words);
        assert_eq!(owned["problems"], json!([]), "{owned}");
        owned["servers"][0].take()
    }

    /// What anyrig says of this server, without asking it.
    fn server(&self, name: &str) -> Value {
        let mut owned = self.result(&["server", "list"]);
        let mut all = owned["servers"].as_array_mut().expect("a list").iter_mut();
        let its = all.find(|one| one["name"] == name);
        its.expect("it is in the list").take()
    }

    fn config(&self) -> String {
        fs::read_to_string(self.home().join("config.toml")).expect("read")
    }

    /// This computer's own folder there.
    fn there(&self, path: &str) -> PathBuf {
        let node = self.result(&["status"])["node"].take();
        let node = node.as_str().expect("an ID").to_owned();
        self.servers
            .home_of(0)
            .join("anyrig-work")
            .join(node)
            .join(path)
    }

    /// Runs this on `homelab` until it is up, and is killed then. Nobody saw the end of it.
    fn loses(&self, script: &str) -> String {
        let before = self.lost();
        let words = ["exec", "homelab", "--", "sh", "-c", script];
        let mut command = self.command(&words);
        let mut program = command.stdout(Stdio::piped()).spawn().expect("it starts");
        let mut up = [0; 3];
        let out = program.stdout.as_mut().expect("piped");
        std::io::Read::read_exact(out, &mut up).expect("it is up");
        assert_eq!(&up, b"up\n");
        kill(&mut program);
        let checked = self.result(&["server", "check", "homelab"]);
        assert_eq!(checked["problems"], json!([]), "it answers");
        // Those of one moment have no order.
        let mut new = self.lost();
        new.retain(|run| !before.contains(run));
        assert_eq!(new.len(), 1, "it stays open");
        new.remove(0)
    }

    /// A command on `homelab` is refused for this reason, and nothing of it is written down.
    fn no_exec(&self, cause: Cause) {
        let (code, answer) = self.json_of(&["exec", "homelab", "--", "true"]);
        assert_eq!(answer["error"]["cause"], cause.name(), "{answer}");
        assert_ne!(code, 0);
    }

    /// The runs that nobody follows any more, the oldest first.
    fn lost(&self) -> Vec<String> {
        let ps = self.result(&["ps"]);
        let all = ps["own_runs"].as_array().expect("a list").iter();
        let open = all.filter(|run| run["may_still_run"] == true);
        open.map(|run| run["id"].as_str().expect("an ID").to_owned())
            .collect()
    }

    fn run_called(&self, id: &str) -> Value {
        let mut past = self.result(&["history", "--since", "90d"]);
        let mut all = past["runs"].as_array_mut().expect("a list").iter_mut();
        all.find(|run| run["id"] == id).expect("it is kept").take()
    }

    /// A clean can tell from now on who works in a folder. Its scripts see only what runs behind the doors now.
    fn sees_its_own(&self) {
        self.servers.show_its_own(0);
        let setup = Setup {
            sees: true,
            ..Setup::default()
        };
        self.is_like(&setup);
    }

    fn is_like(&self, setup: &Setup) {
        self.servers.set_up(0, setup);
        self.servers.cut();
    }
}

fn kill(program: &mut Child) {
    program.kill().expect("killed");
    program.wait().expect("it ended");
}

/// How many programs of this run there are.
fn left(run: &str) -> usize {
    let mark = format!("ANYRIG_RUN={run}");
    let all = fs::read_dir("/proc").expect("Linux").flatten();
    all.filter(|one| {
        let its = fs::read(one.path().join("environ")).unwrap_or_default();
        its.split(|byte| *byte == 0)
            .any(|word| word == mark.as_bytes())
    })
    .count()
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    fs::write(path, text).expect("written");
}

fn names(folder: &Path) -> Vec<String> {
    let all = fs::read_dir(folder).expect("a folder").flatten();
    let mut all: Vec<_> = all
        .map(|one| one.file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

/// The steps stand on each other, so they are one test in parts.
#[test]
fn one_line_of_work_from_add_to_forget() {
    let person = Person::new();
    let before = person.config();
    let id = is_added(&person);
    is_worked_on(&person, &id);
    has_a_command_stopped(&person);
    is_cleaned(&person);

    let forgotten = person.result(&["server", "forget", "homelab"]);
    assert_eq!(forgotten, json!({"name": "homelab", "folders": []}));
    assert_eq!(person.config(), before);
    assert!(!person.home().join("keys").join(&id).exists());
    assert!(person.servers.login().exists() && person.there("").exists());
    person.no_exec(Cause::NotFound);
    assert_eq!(person.servers.was_called(0), "");
}

fn is_added(person: &Person) -> String {
    let before = person.config();
    let added = person.adds(
        "homelab",
        0,
        &["--cost", "0.12", "--description", "In the office"],
    );
    assert_eq!(added["state"], "reachable", "{added}");
    assert_eq!(added["host_key_fingerprint"], person.servers.fingerprint(0));
    assert_eq!(added["price_per_hour"], 120_000);
    assert!(
        added["checked_at"].is_string() && added["specs"]["cpus"].is_u64(),
        "{added}"
    );
    assert!(
        person.config().starts_with(&before),
        "what stood there stays"
    );
    added["id"].as_str().expect("an ID").to_owned()
}

fn is_worked_on(person: &Person, id: &str) {
    // A command runs there, by the name and by the ID, before anything was pushed.
    let work = person.there("");
    for name in ["homelab", id] {
        let ran = person.result_of(&["exec", name, "--", "pwd"]);
        assert_eq!(ran["exit_code"], 0, "{ran}");
        let printed = fs::read_to_string(ran["stdout"].as_str().expect("a file")).expect("kept");
        assert_eq!(Path::new(printed.trim_end()), work);
    }
    write(&person.work().join("app/a"), "one");
    write(&person.work().join("app/.env"), "SECRET=1");
    let pushed = person.result(&["push", "homelab", "app"]);
    assert_eq!(pushed["files"], 1, "{pushed}");
    assert_eq!(names(&person.there("app")), ["a"]);
    let words = [
        "exec",
        "homelab",
        "--",
        "sh",
        "-c",
        "cat a; echo two >b; exit 3",
    ];
    let output = person.run(&words);
    assert_eq!(
        (output.status.code(), &output.stdout[..]),
        (Some(3), &b"one"[..])
    );
    person.result(&["pull", "homelab", "b", "back"]);
    assert_eq!(
        fs::read_to_string(person.work().join("back")).expect("pulled"),
        "two\n"
    );
}

/// The program here dies, and the command there goes on until somebody stops it.
fn has_a_command_stopped(person: &Person) {
    let run = person.loses("sleep 300 & echo up; sleep 300");
    assert!(left(&run) >= 2);
    assert_eq!(person.server("homelab")["open_runs"], 1);
    person.refused(&["server", "forget", "homelab", "--yes"], Cause::Busy);
    let stopped = person.result(&["stop", &run]);
    assert_eq!(stopped["runs"][0]["id"], run);
    assert_eq!((left(&run), person.lost()), (0, vec![]));
}

fn is_cleaned(person: &Person) {
    person.sees_its_own();
    let would = person.result(&["clean", "homelab", "--dry-run"]);
    assert_eq!(
        (&would["folders"][0]["name"], &would["folders"][0]["goes"]),
        (&json!("app"), &json!(true)),
        "{would}"
    );
    assert_eq!(names(&person.there("app")), ["a", "b"]);
    person.sees_its_own();
    let gone = person.result(&["clean", "homelab"]);
    assert_eq!(gone["folders"][0]["goes"], true, "{gone}");
    assert_eq!(names(&person.there("")), [""; 0]);
}

#[test]
fn it_is_added_again_under_the_same_name_and_no_two_are_one() {
    let person = Person::with_a_server();
    let id = person.server("homelab")["id"].take();
    let twice = person.words("other", 0);
    let twice: Vec<_> = twice.iter().map(String::as_str).collect();
    let error = person.refused(&twice, Cause::Usage);
    assert!(
        error["message"].as_str().expect("text").contains("homelab"),
        "{error}"
    );
    person.result(&["server", "forget", "homelab"]);
    let again = person.adds("homelab", 0, &[]);
    assert_ne!(again["id"], id);
    assert_eq!(
        person.result(&["server", "list"])["servers"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
}

/// Only the agent holds the key here, and one server leads to the other.
#[test]
fn it_is_reached_by_an_agent_and_through_another_one() {
    let mut person = Person::new();
    let (ssh, key) = (person.servers.ssh(0), person.servers.fingerprint(0));
    let words = ["server", "add", "homelab", &ssh, "--host-key", &key];
    let owned = person.result(&words);
    let why = owned["problems"][0]["message"].as_str().expect("a problem");
    assert!(why.contains("no ssh agent runs here"), "{owned}");
    assert_eq!(
        person.server("homelab")["state"],
        "not-reachable",
        "{owned}"
    );

    let agent = person.servers.agent();
    person.computer.agent = Some(agent.socket.clone());
    let checked = person.result(&["server", "check"]);
    assert_eq!(checked["problems"], json!([]));
    assert_eq!(checked["servers"][0]["state"], "reachable", "{checked}");
    let words = person.words("behind", 1);
    let words: Vec<_> = words
        .iter()
        .map(String::as_str)
        .chain(["--via", "homelab"])
        .collect();
    person.result(&words);
    let output = person.run(&["exec", "behind", "--", "echo", "hi"]);
    assert_eq!(output.stdout, b"hi\n");
    // The one in between cannot go while it leads somewhere.
    person.refused(&["server", "forget", "homelab", "--yes"], Cause::Busy);
    assert!(person.servers.log(1).contains("Accepted publickey"));
}

/// The clean of a Mac and the shell are tried where the parts are. Here only the ways that need a terminal.
#[test]
fn a_port_there_is_reached_from_here() {
    let person = Person::with_a_server();
    let mut server = Command::new("python3");
    server.args(["-I", "-u", "-c", "import socket\ns = socket.create_server(('127.0.0.1', 0))\nprint(s.getsockname()[1])\nwhile True:\n    c = s.accept()[0]\n    c.sendall(b'hello')\n    c.close()"]);
    let mut server = server
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3 starts");
    let mut line = String::new();
    let out = server.stdout.take().expect("piped");
    std::io::BufRead::read_line(&mut std::io::BufReader::new(out), &mut line).expect("a port");
    let mut forward = person.command(&[
        "forward",
        "homelab",
        &format!("{}:0", line.trim()),
        "--json",
    ]);
    let mut forward = forward.stdout(Stdio::piped()).spawn().expect("it starts");
    let mut said = String::new();
    let out = forward.stdout.take().expect("piped");
    std::io::BufRead::read_line(&mut std::io::BufReader::new(out), &mut said).expect("a line");
    let said: Value = serde_json::from_str(&said).expect("JSON");
    assert_eq!(said["result"]["server_ends_at"], Value::Null, "{said}");
    let address = said["result"]["address"].as_str().expect("an address");
    let heard = wait("an answer", || {
        let mut stream = std::net::TcpStream::connect(address).ok()?;
        let mut heard = String::new();
        std::io::Read::read_to_string(&mut stream, &mut heard).ok()?;
        (!heard.is_empty()).then_some(heard)
    });
    kill(&mut forward);
    kill(&mut server);
    assert_eq!(heard, "hello");
}
