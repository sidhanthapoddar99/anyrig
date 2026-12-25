//! Servers that wait: `anyrig pools`. A pool never has more of them than somebody agreed to and never spends more in a
//! day, a server that is given out is somebody's own, and what waits ends also when nobody looks any more.

mod killed;
mod taken;

use std::{fs, process::Output, thread};

use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

use crate::{
    computer::{CONFIG, Computer, PROJECT, text, wait, watched, write_config},
    pty::Pty,
};

const MINUTE: SignedDuration = SignedDuration::from_mins(1);
const DOORS: usize = 12;
/// Every step of the start of one server.
const OF_A_START: [&str; 9] = [
    "start.recorded",
    "start.proof-written",
    "start.keys-made",
    "start.asked",
    "start.id-written",
    "start.pending",
    "start.answered",
    "start.proved",
    "start.marked",
];

struct Ready {
    computer: Computer,
}

impl Ready {
    /// A pool with these lines beside its type and its limit.
    fn new(day: &str, lines: &str) -> Self {
        let mut computer = Computer::new();
        write_config(&computer, &Self::config(day, lines));
        // Its owner turns it on elsewhere, and programs take servers for this project.
        computer.project(PROJECT);
        fs::create_dir(computer.dir.path().join("elsewhere")).expect("made");
        computer.doors = Some(computer.cloud().answer_ssh(DOORS));
        Self { computer }
    }

    fn watched(day: &str, lines: &str) -> Self {
        watched(|| Self::new(day, lines))
    }

    fn config(day: &str, lines: &str) -> String {
        let caps = CONFIG.replace("day = 10", "day = 40");
        format!("{caps}\n[pools.ci]\ntype = \"t3.small\"\nday = {day}\n{lines}\n")
    }

    /// A person at a terminal, outside the project.
    fn person(&self, words: &[&str]) -> (Option<i32>, String) {
        let mut command = self.computer.command(words);
        command.current_dir(self.computer.dir.path().join("elsewhere"));
        let mut pty = Pty::start(&command, (200, 60), true);
        let code = pty.ended().code();
        (code, pty.text())
    }

    #[track_caller]
    fn on(&self) -> String {
        let (code, said) = self.person(&["pools", "on", "ci", "--yes"]);
        assert_eq!(code, Some(0), "{said}");
        said
    }

    /// A program that dies at this step while it turns the pool on, or on again.
    fn dies_at(&self, step: &str, words: &[&str]) {
        let folder = self.computer.dir.path().join("steps");
        let _ = fs::create_dir(&folder);
        let reached = folder.join(format!("{step}.reached"));
        for old in [&reached, &folder.join(format!("{step}.go"))] {
            let _ = fs::remove_file(old);
        }
        let mut command = self.computer.command(words);
        command
            .current_dir(self.computer.dir.path().join("elsewhere"))
            .env("ANYRIG_STEP_FOLDER", &folder)
            .env("ANYRIG_STEP", step);
        let mut pty = Pty::start(&command, (200, 60), true);
        wait(step, || reached.exists().then_some(()));
        pty.signal(Signal::KILL);
        pty.ended();
    }

    /// One look at it, by its owner, who agrees again to what they see.
    fn looks(&self) {
        self.computer.a_while_later();
        self.person(&["pools", "on", "ci", "--yes"]);
    }

    fn pool(&self) -> Value {
        self.computer.result(&["pools"])["pools"][0].take()
    }

    fn servers(&self) -> Vec<String> {
        let left = self.computer.cloud().left();
        left.into_iter().map(|one| one.id).collect()
    }

    #[track_caller]
    fn has_at_most(&self, most: usize, step: &str) {
        let servers = self.servers();
        assert!(servers.len() <= most, "{step}: {servers:?}");
    }

    fn up(&self, more: &[&str]) -> Output {
        self.computer
            .run(&[&["up", "--pool", "ci", "--json"], more].concat())
    }

    /// Takes a server, or starts one.
    fn takes(&self, more: &[&str]) -> Value {
        let output = self.up(more);
        let mut answer: Value = serde_json::from_slice(&output.stdout).expect("an answer");
        assert_eq!(answer["ok"], true, "{answer}");
        answer["result"].take()
    }

    fn off(&self) {
        self.computer.result(&["pools", "off", "ci", "--yes"]);
    }

    #[track_caller]
    fn is_over(&self, step: &str) {
        assert_eq!(self.computer.cloud().left(), [], "{step}");
        assert_eq!(
            self.computer.result(&["ps"])["servers"],
            json!([]),
            "{step}"
        );
        assert_eq!(self.pool()["state"], "off", "{step}");
    }

    #[track_caller]
    fn comes_by_itself(&self, what: &str, mut is_so: impl FnMut() -> bool) {
        let mut looks = 0;
        wait(what, || {
            looks += 1;
            if looks % 100 == 1 {
                self.computer.cloud().pass_time(MINUTE);
            }
            is_so().then_some(())
        });
    }

    fn kills_the_service(&self) {
        for id in self.computer.services() {
            let id = Pid::from_raw(i32::try_from(id).expect("an ID")).expect("an ID");
            let _ = kill_process(id, Signal::KILL);
        }
        wait("its end", || {
            self.computer.services().is_empty().then_some(())
        });
    }
}

/// Runs all of them at the same moment, each on a thread of its own.
fn at_once<T: Send>(many: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    thread::scope(|scope| {
        let work = &work;
        let all: Vec<_> = (0..many)
            .map(|one| scope.spawn(move || work(one)))
            .collect();
        all.into_iter()
            .map(|one| one.join().expect("it ran"))
            .collect()
    })
}

/// It starts servers by itself from then on, so a program never turns one on, and the whole price is in sight before.
#[test]
fn only_a_person_turns_a_pool_on_and_sees_what_it_costs_until_its_end() {
    let ready = Ready::new("6", "ready = 2");
    let why = ready
        .computer
        .refused(&["pools", "on", "ci", "--yes"], Cause::NotOptedIn);
    assert!(
        why["message"]
            .as_str()
            .expect("words")
            .contains("by a person"),
        "{why}"
    );
    let plan = ready.computer.run(&["pools", "on", "ci", "--dry-run"]);
    assert_eq!(
        plan.status.code(),
        Some(i32::from(Cause::Project.exit_code())),
        "{plan:?}"
    );
    assert_eq!(ready.computer.cloud().starts(), 0);

    let mut command = ready.computer.command(&["pools", "on", "ci"]);
    command.current_dir(ready.computer.dir.path().join("elsewhere"));
    let mut pty = Pty::start(&command, (200, 60), true);
    pty.wait_for("Type y for yes: ", 0);
    for words in ["2 of t3.small wait", "$0.72", "$6.00", "$42.00"] {
        assert!(pty.text().contains(words), "{words}: {}", pty.text());
    }
    pty.write("n\r");
    assert_eq!(
        pty.ended().code(),
        Some(i32::from(Cause::Stopped.exit_code()))
    );
    assert_eq!(ready.computer.cloud().starts(), 0);
    assert_eq!(ready.pool()["state"], "off");

    ready.on();
    assert_eq!(ready.servers().len(), 2);
    let pool = ready.pool();
    assert_eq!(
        (&pool["ready"], &pool["price_per_hour"]),
        (&json!(2), &json!(720_000)),
        "{pool}"
    );
    ready.off();
    ready.is_over("off");
}

/// Waiting is what they are there for, so nobody calls them idle, and everywhere it says what that costs.
#[test]
fn every_list_says_what_waiting_costs() {
    let ready = Ready::new("6", "ready = 2");
    ready.on();
    let listed = ready.computer.result(&["ps"]);
    let its = &listed["waiting"][0];
    assert_eq!(
        (&its["pool"], &its["price_per_hour"]),
        (&json!("ci"), &json!(720_000)),
        "{listed}"
    );
    for one in listed["servers"].as_array().expect("a list") {
        assert_eq!(one["started_for"]["what"], "pool", "{one}");
    }
    ready.computer.cloud().pass_time(MINUTE * 30);
    for (words, says) in [
        (&["ps"][..], "2 servers wait in pool ci for $0.72/h"),
        (&["report"][..], "1h 00m for $0.72, and $0.72/h now"),
        (&["usage"][..], "waits in pool ci"),
        (&["pools"][..], "2 of 2"),
    ] {
        let said = ready.computer.run(words);
        assert!(text(&said.stdout).contains(says), "{words:?}: {said:?}");
    }
    ready.off();
    ready.is_over("off");
    let ps = ready.computer.result(&["ps"]);
    assert_eq!(ps["waiting"], json!([]));
}

/// Nobody has to remember it.
#[test]
fn a_pool_ends_by_itself_after_its_last_day() {
    let ready = Ready::new("30", "ready = 1\nhours = 24\ndays = 1\nidle = \"24h\"");
    let (_, said) = ready.person(&["pools", "on", "ci", "--dry-run"]);
    assert!(said.contains("$30.00"), "{said}");
    ready.on();
    ready.computer.cloud().pass_time(MINUTE * 60 * 25);
    assert_eq!(
        ready.computer.cloud().left(),
        [],
        "its servers never outlive it"
    );
    ready.computer.result(&["pools", "off", "ci", "--yes"]);
    ready.is_over("its last day");
    assert_eq!(ready.computer.cloud().starts(), 1);
}
