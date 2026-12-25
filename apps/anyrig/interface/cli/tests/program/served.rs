//! What pages asked the running service for: its own end, a crash and an update in the middle of it.

use std::{
    io::{BufRead, BufReader, Read, Write},
    process::ExitStatus,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use rustix::process::Signal;
use serde_json::{Value, json};

use crate::{
    computer::{Computer, Paused, wait},
    replace, send, sign_in,
    stopped::{signal, stopped_code},
};

/// Every step of a start, and how many servers the provider was asked for by then.
const START: [(&str, usize); 10] = [
    ("up.agreed", 0),
    ("start.recorded", 0),
    ("start.proof-written", 0),
    ("start.keys-made", 0),
    ("start.asked", 1),
    ("start.id-written", 1),
    ("start.pending", 1),
    ("start.answered", 1),
    ("start.marked", 1),
    ("start.proved", 1),
];

/// A service that waits at a step of what a page asks for, and that page.
pub(crate) struct Served {
    pub(crate) paused: Paused,
    port: u16,
    token: String,
    /// What it said beside its answer so far.
    said: Arc<Mutex<String>>,
}

impl Served {
    pub(crate) fn at(computer: &Computer, step: &str) -> Self {
        let words = ["serve", "--port", "0"];
        let mut paused = computer.will_wait("--default-signal=INT,HUP", step, &words);
        let mut lines = BufReader::new(paused.process.stdout.as_mut().expect("piped")).lines();
        let link = lines.find_map(|line| {
            let line = line.expect("text");
            line.contains("#key=").then_some(line)
        });
        let link = link.expect("a link");
        let (url, key) = link.split_once("/#key=").expect("a key");
        let port = url.rsplit_once(':').expect("a port").1;
        let port = port.parse().expect("a port");
        let said = Arc::new(Mutex::new(String::new()));
        let notes = BufReader::new(paused.process.stderr.take().expect("piped"));
        let into = said.clone();
        thread::spawn(move || {
            for line in notes.lines().map_while(Result::ok) {
                into.lock().expect("no panic").push_str(&(line + "\n"));
            }
        });
        Self {
            token: sign_in(port, key),
            paused,
            port,
            said,
        }
    }

    fn said(&self) -> String {
        self.said.lock().expect("no panic").clone()
    }

    #[track_caller]
    fn heard(&self, words: &str) {
        wait(words, || self.said().contains(words).then_some(()));
    }

    /// Waits until it ends, and gives how it did and all that it said.
    fn ends(&mut self) -> (ExitStatus, String) {
        let status = wait("its end", || self.paused.process.try_wait().expect("asked"));
        // The last line can still be on its way.
        thread::sleep(Duration::from_millis(50));
        (status, self.said())
    }

    fn is_killed(&mut self) {
        self.paused.process.kill().expect("killed");
        self.paused.process.wait().expect("ended");
    }

    /// What it answers to this page.
    pub(crate) fn act(&self, path: &str, body: &Value) -> Value {
        let answer = send(
            self.port,
            &format!("POST {path}"),
            &self.token,
            &body.to_string(),
        );
        let (_, body) = answer.split_once("\r\n\r\n").expect("a body");
        serde_json::from_str(body).expect("JSON")
    }

    /// What a page sends once the person has said yes to the price, with the project file that came with it.
    fn wanted(&self, key: &str) -> Value {
        let form = json!({"server_type": "t3.small", "time": "2h", "name": "demo"});
        let quote = self.act("/api/start/quote", &form);
        let project = &quote["result"]["project"];
        json!({"key": key, "form": form, "most": 720_000, "project": project})
    }

    pub(crate) fn start(&self, key: &str) {
        let answer = self.act("/api/start", &self.wanted(key));
        assert_eq!(answer["ok"], true, "{answer}");
    }

    /// The first line of what an open page hears.
    fn hears(&self) -> Value {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", self.port)).expect("open");
        write!(
            stream,
            "GET /api/live HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\n\r\n",
            self.token
        )
        .expect("asked");
        let mut all = Vec::new();
        let mut some = [0; 4096];
        loop {
            let count = stream.read(&mut some).expect("read");
            all.extend_from_slice(&some[..count]);
            let said = String::from_utf8_lossy(&all).into_owned();
            let line = said.lines().find(|line| line.starts_with('{'));
            if let Some(line) = line.and_then(|line| serde_json::from_str(line).ok()) {
                return line;
            }
            assert!(count > 0, "no line: {said}");
        }
    }

    /// Waits until the job with this key is finished.
    pub(crate) fn result(&self, key: &str) -> Value {
        wait("the end of a job", || {
            let mut line = self.hears();
            let jobs = line["result"]["jobs"].as_array_mut().expect("a list");
            let job = jobs.iter_mut().find(|job| job["key"] == key)?.take();
            (job["state"] != "running" && job["state"] != "stopping").then_some(job)
        })
    }
}

#[test]
pub(crate) fn ctrl_c_on_the_service_ends_what_a_page_started_at_every_step() {
    for (step, asked) in START {
        let computer = Computer::ready();
        let mut served = Served::at(&computer, step);
        served.start("k");
        served.paused.arrives();
        signal(&served.paused, Signal::INT);
        served.heard("this is still at work: Starting demo");
        served.heard("What was started is ended first");
        let late = served.act("/api/start", &served.wanted("late"));
        assert_eq!(late["error"]["cause"], "busy", "{step}: {late}");
        served.paused.go();
        let (status, said) = served.ends();
        assert!(status.success(), "{step}: {said}");
        assert!(said.contains("Starting demo was stopped"), "{step}: {said}");
        let left = if asked == 0 {
            "Nothing was started."
        } else {
            "The provider says that the server is gone again."
        };
        assert!(said.contains(left), "{step}: {said}");
        assert_eq!(computer.cloud().starts(), asked, "{step}");
        assert_eq!(computer.cloud().left(), [], "{step}");
        let started = computer.result(&["up", "--type", "t3.small"]);
        assert_eq!(started["settled"], json!([]), "{step}");
    }
}

#[test]
fn a_second_ctrl_c_stops_the_service_at_once_and_says_what_may_still_run() {
    let computer = Computer::ready();
    let mut served = Served::at(&computer, "start.asked");
    served.start("k");
    served.paused.arrives();
    signal(&served.paused, Signal::INT);
    served.heard("What was started is ended first");
    signal(&served.paused, Signal::INT);
    let (status, said) = served.ends();
    assert_eq!(status.code(), stopped_code(), "{said}");
    let id = computer.result(&["ps"])["servers"][0]["id"].clone();
    let id = id.as_str().expect("an ID");
    for words in [
        format!("server {id} may still run and cost money"),
        "anyrig settles it before its next start".to_owned(),
        format!("anyrig down {id}"),
    ] {
        assert!(said.contains(&words), "{words}: {said}");
    }
    computer.result(&["down", id]);
    assert_eq!(computer.cloud().left(), []);
}

#[test]
fn an_end_that_fails_while_the_service_stops_is_said_and_not_hidden() {
    let computer = Computer::ready();
    let mut served = Served::at(&computer, "start.pending");
    served.start("k");
    served.paused.arrives();
    computer.cloud().make_trouble(
        anyrig_fake::Operation::End,
        anyrig_fake::Trouble::NotAllowed,
    );
    signal(&served.paused, Signal::TERM);
    served.heard("What was started is ended first");
    served.paused.go();
    let (status, said) = served.ends();
    let code = Some(i32::from(Cause::CannotTell.exit_code()));
    assert_eq!(status.code(), code, "{said}");
    assert!(said.contains("may still run and cost money"), "{said}");
    assert_eq!(computer.cloud().left().len(), 1);
}

/// The service is killed where it stands. The next start with the same key gets one server, and nothing else
/// is left.
#[test]
pub(crate) fn a_crash_of_the_service_at_any_step_of_a_start_leaves_one_server_at_most() {
    for (step, _) in START {
        let computer = Computer::ready();
        let mut served = Served::at(&computer, step);
        served.start("k");
        served.paused.arrives();
        served.is_killed();

        let next = Served::at(&computer, "none");
        next.start("k");
        let mut job = next.result("k");
        let mut open = 1;
        if job["state"] == "failed" {
            // The provider may just be making it, so it counts as one that can cost money for a while. A
            // background service may have closed one that nobody was asked for.
            let servers = computer.result(&["ps"])["servers"].take();
            let servers = servers.as_array().expect("a list");
            let ids: Vec<_> = servers.iter().map(|server| &server["id"]).collect();
            assert_eq!(
                job["failure"]["left"]["may_run"],
                json!(ids),
                "{step}: {job}"
            );
            assert!(computer.tether.is_some() || ids.len() == 1, "{step}");
            assert_eq!(computer.cloud().left(), [], "{step}");
            computer.cloud().pass_time(SignedDuration::from_mins(15));
            next.start("again");
            job = next.result("again");
            // The money of the first one stays set aside until its end.
            open += ids.len();
        }
        assert_eq!(job["state"], "done", "{step}: {job}");
        let left = computer.cloud().left();
        assert_eq!(left.len(), 1, "{step}");
        let tag = left[0].tag.as_ref().map(ToString::to_string);
        assert_eq!(tag.as_deref(), job["servers"][0].as_str(), "{step}");
        assert_eq!(computer.result(&["ps"])["open_servers"], open, "{step}");
    }
}

#[test]
pub(crate) fn a_crash_of_the_service_in_an_extension_or_an_end_is_settled_by_asking_again() {
    let end_of = |computer: &Computer| computer.result(&["ps"])["servers"][0]["proved_end"].clone();
    for step in ["extend.reserved", "extend.moved", "extend.proved"] {
        let computer = Computer::ready();
        let id = computer.up("demo", &["--for", "2h"]);
        let mut served = Served::at(&computer, step);
        let ask = json!({"id": id, "time": "1h"});
        let quote = served.act("/api/extend/quote", &ask)["result"].take();
        let extend = json!({"key": "e", "id": id, "end": quote["end"], "most": quote["most"]});
        assert_eq!(served.act("/api/extend", &extend)["ok"], true);
        served.paused.arrives();
        served.is_killed();

        let next = Served::at(&computer, "none");
        next.act("/api/extend", &extend);
        next.result("e");
        assert_eq!(end_of(&computer), quote["end"], "{step}");
        let end = computer.cloud().end_of(&computer.cloud().left()[0].id);
        assert_eq!(json!(end), quote["end"], "{step}");
    }
    for step in [
        "end.recorded",
        "end.asked",
        "end.gone",
        "end.closed",
        "end.key-deleted",
    ] {
        let computer = Computer::ready();
        let id = computer.up("demo", &[]);
        let mut served = Served::at(&computer, step);
        let end = json!({"key": "x", "ids": [id], "typed": "demo"});
        assert_eq!(served.act("/api/end", &end)["ok"], true);
        served.paused.arrives();
        served.is_killed();

        let next = Served::at(&computer, "none");
        assert_eq!(next.act("/api/end", &end)["ok"], true, "{step}");
        let job = next.result("x");
        assert_eq!(job["state"], "done", "{step}: {job}");
        assert_eq!(computer.cloud().left(), [], "{step}");
        assert_eq!(computer.result(&["ps"])["open_servers"], 0, "{step}");
    }
}

#[test]
fn an_update_waits_until_a_start_is_done() {
    let computer = Computer::ready();
    let mut served = Served::at(&computer, "start.answered");
    let process = served.paused.process.id();
    served.start("k");
    served.paused.arrives();
    replace(&computer.program);
    served.heard("It takes over once what is at work is done");
    // Longer than it takes to notice the new program twice.
    thread::sleep(Duration::from_millis(2500));
    let line = served.hears();
    assert_eq!(line["result"]["jobs"][0]["state"], "running", "{line}");

    served.paused.go();
    served.heard("restarting on the new version");
    // The page that was signed in goes on, and its server is there.
    let line = wait("the new program", || {
        thread::sleep(Duration::from_millis(50));
        std::net::TcpStream::connect(("127.0.0.1", served.port)).ok()?;
        let line = served.hears();
        (line["result"]["jobs"] == json!([])).then_some(line)
    });
    assert_eq!(served.paused.process.id(), process);
    let server = &line["result"]["snapshot"]["servers"][0];
    assert_eq!(
        (&server["name"], &server["state"]),
        (&json!("demo"), &json!("proved"))
    );
    assert_eq!(computer.cloud().left().len(), 1);
}
