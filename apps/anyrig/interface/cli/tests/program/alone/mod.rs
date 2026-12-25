//! Commands that go on without this computer: `anyrig jobs`. A command never begins twice unless a person allowed
//! that, never runs on two servers at once, and no server stays that nobody finds.

mod any;
mod frame;
mod goes_on;
mod killed;
mod refused;
mod saves;
mod simple;
mod stays;
mod traffic;
mod watched;

use std::{fs, path::PathBuf};

use anyrig_fake::Links;
use jiff::SignedDuration;
use serde_json::{Value, json};

use crate::computer::{Computer, wait, watched};

const START: [&str; 7] = [
    "jobs", "start", "--type", "t3.small", "--name", "demo", "--yes",
];
/// What a person says who allows other servers after the first one.
const GOES_ON: [&str; 6] = ["--capacity", "spot", "--within", "12h", "--max-usd", "4"];

/// A computer whose provider rents spot servers and answers for the addresses of its files.
struct Alone {
    // Before the folder, because the files lie in it.
    _links: Links,
    computer: Computer,
}

impl Alone {
    fn new() -> Self {
        Self::with(Computer::ready())
    }

    /// The same with the background service.
    fn watched() -> Self {
        Self::with(watched(Computer::ready))
    }

    fn with(computer: Computer) -> Self {
        let cloud = computer.cloud();
        cloud.rent_spot();
        Self {
            _links: cloud.answer_links(),
            computer,
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.computer.dir.path().join(name)
    }

    /// A command that writes down that it began, says so, and goes on until the test lets it end.
    fn script(&self) -> String {
        let (began, go) = (self.file("began"), self.file("go"));
        format!(
            "echo \"$PWD $ANYRIG_SAVED\" >>'{}'; echo \"began at $ANYRIG_SAVED\"; [ -e work ] && cat work; \
             echo \"$((ANYRIG_SAVED + 1))\" >>work; while [ ! -s '{}' ]; do sleep 0.02; done; exit \"$(cat '{}')\"",
            began.display(),
            go.display(),
            go.display()
        )
    }

    fn lets_it_end(&self) {
        self.ends_with(3);
    }

    fn ends_with(&self, code: u8) {
        let new = self.file("new");
        fs::write(&new, code.to_string()).expect("written");
        fs::rename(new, self.file("go")).expect("renamed");
    }

    /// One line for each time that the command began, on whatever server.
    fn began(&self) -> Vec<String> {
        let text = fs::read_to_string(self.file("began")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// The words that leave this script on a server of its own.
    fn words<'w>(more: &[&'w str], script: &'w str) -> Vec<&'w str> {
        [&START[..], more, &["--json", "--", "sh", "-c", script]].concat()
    }

    fn start(&self, more: &[&str]) -> String {
        let script = self.script();
        let started = self.computer.result_of(&Self::words(more, &script));
        self.begins();
        started["job"]["job"]["id"]
            .as_str()
            .expect("an ID")
            .to_owned()
    }

    /// Waits until the command has begun.
    fn begins(&self) {
        self.begins_again(1);
    }

    #[track_caller]
    fn begins_again(&self, times: usize) {
        wait("its beginning", || {
            (self.began().len() >= times).then_some(())
        });
    }

    fn show(&self, id: &str) -> Value {
        self.computer.result(&["jobs", "show", id])
    }

    /// Waits for the job, and gives its exit code and what is known of it.
    fn waits(&self, id: &str) -> (i32, Value) {
        self.computer.json_of(&["jobs", "wait", id, "--json"])
    }

    /// The only job that there is.
    fn only(&self) -> String {
        let all = self.computer.result(&["jobs", "--all", "--known"]);
        let all = all["jobs"].as_array().expect("a list");
        assert_eq!(all.len(), 1, "{all:?}");
        all[0]["id"].as_str().expect("an ID").to_owned()
    }

    fn output(&self, id: &str) -> String {
        let output = self.computer.run(&["jobs", "output", id]);
        String::from_utf8(output.stdout).expect("text")
    }

    /// The provider's IDs of the servers that run.
    fn servers(&self) -> Vec<String> {
        let left = self.computer.cloud().left();
        left.into_iter().map(|one| one.id).collect()
    }

    /// Waits until the save with this number is whole, by the server's own word.
    #[track_caller]
    fn saves(&self, id: &str, number: u64) {
        // The loop on the server looks at its clock, which is the one of the cloud.
        self.computer
            .cloud()
            .pass_time(SignedDuration::from_mins(10));
        wait("a whole save", || {
            let saves = self.computer.result(&["jobs", "saves", id]);
            let saves = saves["saves"].as_array().expect("a list").clone();
            let is_it = |one: &Value| one["number"] == number && one["is_whole"] == true;
            saves.iter().any(is_it).then_some(())
        });
    }

    /// The provider takes the only server back.
    fn takes_back(&self) {
        let servers = self.servers();
        assert_eq!(servers.len(), 1, "{servers:?}");
        self.computer.cloud().take_back(&servers[0]);
        self.computer.a_while_later();
    }

    /// Nothing runs, and every record is closed.
    #[track_caller]
    fn is_over(&self) {
        assert_eq!(self.computer.cloud().left(), []);
        assert_eq!(self.computer.result(&["ps"])["servers"], json!([]));
    }

    /// Makes a bucket for saves, and gives the provider's own ID of it.
    fn bucket(&self, name: &str) -> String {
        let words = ["bucket", "make", name, "--for", "saves"];
        self.computer.result(&words);
        let all = self.computer.result(&["bucket", "ls"]);
        let all = all["kept"].as_array().expect("a list");
        let its = all.iter().find(|one| one["name"] == name).expect("there");
        its["provider_id"].as_str().expect("an ID").to_owned()
    }

    fn files(&self, bucket: &str) -> Vec<String> {
        self.computer.cloud().files_in(bucket).into_keys().collect()
    }
}
