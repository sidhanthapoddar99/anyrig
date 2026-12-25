//! Many servers as one: `anyrig fleets`. There are never more of them than a person agreed to, none stays that nobody
//! finds, and no piece of the work is done twice by itself or gets lost without a word.

mod killed;
mod lost;
mod simple;
mod stays;

use std::{fs, path::PathBuf};

use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

use crate::computer::{CONFIG, Computer, PROJECT, text, wait, watched, write_config};

const MINUTE: SignedDuration = SignedDuration::from_mins(1);
/// Ten of them, two for lost ones, and one that has nothing to do with them.
const DOORS: usize = 13;

struct Many {
    computer: Computer,
}

impl Many {
    fn new() -> Self {
        let mut computer = Computer::new();
        write_config(&computer, &CONFIG.replace("day = 10", "day = 40"));
        computer.project(PROJECT);
        computer.doors = Some(computer.cloud().answer_ssh(DOORS));
        Self { computer }
    }

    /// The same with the background service.
    fn watched() -> Self {
        watched(Self::new)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.computer.dir.path().join(name)
    }

    /// A command that writes down its task and its server, says so, and goes on until the test lets it end.
    fn script(&self) -> String {
        let (began, go) = (self.file("began"), self.file("go"));
        format!(
            "echo \"$ANYRIG_TASK $ANYRIG_FLEET_NUMBER\" >>'{}'; echo \"task $ANYRIG_TASK\"; echo \"$ANYRIG_TASK\" >result; \
             while [ ! -s '{}' ]; do sleep 0.02; done; exit \"$(cat '{}')\"",
            began.display(),
            go.display(),
            go.display()
        )
    }

    /// From now on each command ends at once, with this code.
    fn ends_with(&self, code: u8) {
        let new = self.file("new");
        fs::write(&new, code.to_string()).expect("written");
        fs::rename(new, self.file("go")).expect("renamed");
    }

    /// One line for each time that a task began, with the number of the server behind it.
    fn began(&self) -> Vec<String> {
        let text = fs::read_to_string(self.file("began")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    #[track_caller]
    fn begins(&self, times: usize) {
        wait("the beginning of the tasks", || {
            (self.began().len() >= times).then_some(())
        });
    }

    fn list(&self, tasks: usize) -> String {
        let lines: String = (1..=tasks).map(|one| format!("t{one}\n")).collect();
        let file = self.file("tasks");
        fs::write(&file, lines).expect("written");
        file.display().to_string()
    }

    /// The words that start a fleet of so many servers with this script.
    fn words<'w>(count: &'w str, more: &[&'w str], script: &'w str) -> Vec<&'w str> {
        let start = [
            "fleets", "start", "bench", "--type", "t3.small", "--yes", "--count", count,
        ];
        let time = if more.contains(&"--for") {
            &[][..]
        } else {
            &["--for", "2h"]
        };
        [
            &start[..],
            time,
            more,
            &["--json", "--", "sh", "-c", script, "it"],
        ]
        .concat()
    }

    fn start(&self, count: &str, more: &[&str]) -> Value {
        let script = self.script();
        self.computer.result_of(&Self::words(count, more, &script))["fleet"].take()
    }

    /// One look at it, as the service takes one, and no more than that.
    fn looks(&self) {
        self.computer.a_while_later();
        let words = ["fleets", "wait", "bench", "--json"];
        drop(self.computer.until("fleet.looked", &words));
    }

    /// The program that is at this dies at that step.
    fn is_killed(&self, step: &str, words: &[&str]) {
        drop(self.computer.until(step, words));
    }

    fn show(&self) -> Value {
        let all = self.computer.result(&["fleets", "--all"]);
        let all = all["fleets"].as_array().expect("a list");
        assert_eq!(all.len(), 1, "{all:?}");
        let id = all[0]["id"].as_str().expect("an ID");
        self.computer.result(&["fleets", "show", id])["fleet"].take()
    }

    /// Waits for its work, and gives the exit code and what is known of it.
    fn waits(&self) -> (i32, Value) {
        let (code, mut answer) = self
            .computer
            .json_of(&["fleets", "wait", "bench", "--json"]);
        (code, answer["result"]["fleet"].take())
    }

    fn servers(&self) -> Vec<String> {
        let left = self.computer.cloud().left();
        left.into_iter().map(|one| one.id).collect()
    }

    /// The provider takes the server of this member back.
    fn takes_back(&self, number: usize) {
        let name = format!("bench-{number}");
        let open = self.computer.result(&["ps"]);
        let mut open = open["servers"].as_array().expect("a list").iter();
        let its = open.find(|one| one["name"] == name).expect("it runs");
        let id = its["provider_id"].as_str().expect("an ID");
        self.computer.cloud().end_in_console(id);
        self.computer.a_while_later();
    }

    #[track_caller]
    fn is_over(&self, step: &str) {
        assert_eq!(self.computer.cloud().left(), [], "{step}");
        assert_eq!(
            self.computer.result(&["ps"])["servers"],
            json!([]),
            "{step}"
        );
        assert_eq!(
            self.computer.result(&["fleets"])["fleets"],
            json!([]),
            "{step}"
        );
    }

    #[track_caller]
    fn has_at_most(&self, most: usize, step: &str) {
        let servers = self.servers();
        assert!(servers.len() <= most, "{step}: {servers:?}");
    }

    fn refused(&self, words: &[&str], cause: Cause) -> Value {
        let (code, mut answer) = self.computer.json_of(words);
        assert_eq!(code, i32::from(cause.exit_code()), "{answer}");
        answer["error"].take()
    }
}

fn tasks(fleet: &Value) -> Vec<(u64, String)> {
    let all = fleet["task_list"].as_array().expect("a list");
    let one = |task: &Value| {
        let state = task["state"].as_str().expect("a state");
        (task["number"].as_u64().expect("a number"), state.to_owned())
    };
    all.iter().map(one).collect()
}

impl Many {
    /// Lets the time pass that the service waits between two looks, until this is so.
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

    /// Kills the service, as the system does when its memory runs out.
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
