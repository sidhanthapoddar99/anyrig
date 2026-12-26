//! A model that is served: `anyrig models`. Its server ends in every case, only this computer reaches it, and its
//! secrets lie nowhere but on the server.

mod boxed;
mod ended;
mod killed;
mod reached;
mod secret;

use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Output,
    sync::atomic::{AtomicU16, Ordering},
    time::Duration,
};

use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

use crate::computer::{CONFIG, Computer, PROJECT, holds, text, wait, watched, write_config};

const MINUTE: SignedDuration = SignedDuration::from_mins(1);
const QUIET: &str = "\
vllm:num_requests_running 0
vllm:num_requests_waiting 0
vllm:prompt_tokens_total 1000
vllm:generation_tokens_total 4000
";

struct Served {
    computer: Computer,
    /// The port on the server.
    port: String,
}

impl Served {
    fn new() -> Self {
        let mut computer = Computer::new();
        write_config(&computer, &CONFIG.replace("day = 10", "day = 40"));
        computer.project(PROJECT);
        computer.doors = Some(computer.cloud().answer_ssh(3));
        let folder = computer.dir.path().join("model");
        fs::create_dir(&folder).expect("made");
        fs::write(folder.join("model.py"), include_str!("model.py")).expect("written");
        let port = free_port().to_string();
        let its = Self { computer, port };
        its.says("well", "yes");
        its
    }

    /// The same with the background service.
    fn watched() -> Self {
        watched(Self::new)
    }

    fn folder(&self) -> PathBuf {
        self.computer.dir.path().join("model")
    }

    /// What the model does from now on.
    fn says(&self, name: &str, what: &str) {
        let new = self.folder().join("new");
        fs::write(&new, what).expect("written");
        fs::rename(new, self.folder().join(name)).expect("renamed");
    }

    fn no_longer(&self, name: &str) {
        fs::remove_file(self.folder().join(name)).expect("it was there");
    }

    fn lines(&self, name: &str) -> Vec<String> {
        let text = fs::read_to_string(self.folder().join(name)).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// The words that start it on a server of its own.
    fn words<'w>(&'w self, more: &[&'w str], script: &'w str) -> Vec<&'w str> {
        let start = [
            "models", "start", "chat", "--type", "t3.small", "--for", "4h", "--yes", "--json",
            "--port", &self.port,
        ];
        [&start[..], more, &["--", "python3", script]].concat()
    }

    fn script(&self) -> String {
        self.folder().join("model.py").display().to_string()
    }

    fn start(&self, more: &[&str]) -> Value {
        let script = self.script();
        let words = self.words(more, &script);
        self.computer.result_of(&words)["model"].take()
    }

    /// Starts it, and does not wait until it answers.
    fn begins(&self, more: &[&str]) -> Value {
        self.start(&[more, &["--no-wait"]].concat())
    }

    fn show(&self) -> Value {
        let all = self.computer.result(&["models", "--all"]);
        let id = all["models"][0]["id"].as_str().expect("an ID");
        self.computer.result(&["models", "show", id])["model"].take()
    }

    /// Lets the time pass that the service waits between two looks, until this is so.
    #[track_caller]
    fn comes_by_itself(&self, what: &str, mut is_so: impl FnMut(&Value) -> bool) -> Value {
        let mut looks = 0;
        wait(what, || {
            looks += 1;
            if looks % 20 == 1 {
                self.computer.cloud().pass_time(MINUTE);
            }
            let now = self.show();
            is_so(&now).then_some(now)
        })
    }

    #[track_caller]
    fn becomes(&self, state: &str) -> Value {
        self.comes_by_itself(state, |now| now["state"] == state)
    }

    /// Nothing of it costs money any more, and no way to it is open.
    #[track_caller]
    fn is_over(&self, step: &str) {
        assert_eq!(self.computer.cloud().left(), [], "{step}");
        let open = self.computer.result(&["ps"]);
        assert_eq!(open["servers"], json!([]), "{step}");
        let open = self.computer.result(&["models"]);
        assert_eq!(open["models"], json!([]), "{step}");
        self.has_no_way(step);
    }

    #[track_caller]
    fn has_no_way(&self, step: &str) {
        let what = format!("{step}: the end of the ways to it");
        wait(&what, || self.ways().is_empty().then_some(()));
    }

    /// The programs of this computer that lead to the model.
    fn ways(&self) -> Vec<String> {
        let leads = format!(":127.0.0.1:{}", self.port);
        let mut all = processes();
        all.retain(|line| line.contains(&leads));
        all
    }

    /// The one server that there is, as the provider names it.
    fn server(&self) -> String {
        let mut left = self.computer.cloud().left();
        assert_eq!(left.len(), 1, "{left:?}");
        left.remove(0).id
    }
}

impl Served {
    /// Starts it with programs of the test's own in the place of the server's.
    fn runs_with(&self, words: &[&str], programs: &[(&str, &str)]) -> (i32, Value) {
        let (signals, step) = ("--default-signal=INT,HUP", "model.rented");
        let mut paused = self.computer.will_wait(signals, step, words);
        paused.arrives();
        let server = self.computer.cloud().server_folder(&self.server());
        let system = server.expect("a folder").join("system");
        for (name, script) in programs {
            let path = system.join(name);
            fs::write(&path, script).expect("written");
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("changed");
        }
        let output = paused.finish();
        let answer = serde_json::from_slice(&output.stdout).expect("an answer");
        (output.status.code().expect("a code"), answer)
    }
}

/// A port that nobody has, below those that the system gives out by itself. One of those would soon belong to another
/// test, because a model takes its port a while after this.
/// Check all IPv4 addresses because a port free on loopback may be taken on another interface.
fn free_port() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    // Many test processes run at once, so two of them should rarely begin at the same one.
    let first = u16::try_from(std::process::id() % 1200).unwrap_or(0) * 10;
    loop {
        let port = 20_000 + (first + NEXT.fetch_add(1, Ordering::Relaxed) % 1000) % 12_000;
        if TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok() {
            return port;
        }
    }
}

/// The command line of every process of this computer.
fn processes() -> Vec<String> {
    let all = fs::read_dir("/proc").expect("a list").flatten();
    let line = |one: fs::DirEntry| fs::read(one.path().join("cmdline")).ok();
    all.filter_map(line)
        .map(|line| String::from_utf8_lossy(&line).replace('\0', " "))
        .collect()
}

/// Asks the model for something as a program of this computer does. Nothing when nobody answers.
fn asks(address: &str, path: &str, key: &str) -> Option<String> {
    let port = address.strip_prefix("http://127.0.0.1:")?;
    let port = port.trim_end_matches("/v1").parse().ok()?;
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).ok()?;
    let limit = Some(Duration::from_secs(5));
    stream.set_read_timeout(limit).ok()?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {key}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    answer.starts_with("HTTP/1.").then_some(answer)
}

fn address(model: &Value) -> &str {
    model["address"].as_str().expect("an address")
}

fn is_running(output: &Output) -> Value {
    let answer: Value = serde_json::from_slice(&output.stdout).expect("an answer");
    assert_eq!(answer["ok"], true, "{answer}");
    answer
}
