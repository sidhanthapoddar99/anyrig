//! What is kept without a server: buckets, snapshots and images, what a program that is killed leaves of them, and
//! what they cost. Nothing here may stay at the provider without a record that counts it.

mod copies;
mod ends;
mod images;
mod killed;
mod money;
mod rules;
mod starts;
mod still;
mod traffic;

use std::{fs, io::Read, path::PathBuf};

use anyrig_fake::Links;
use jiff::SignedDuration;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::Value;

use crate::computer::{Computer, Paused};

/// Longer than the provider takes to show what it was asked for.
const LATE: SignedDuration = SignedDuration::from_mins(11);
const DAY: SignedDuration = SignedDuration::from_hours(24);
/// One piece of a large file, and a little more, so that it goes in two.
const LARGE: u64 = (64 << 20) + 5;

/// A computer whose provider also answers for the addresses of its files.
struct Keeps {
    // Before the folder, because the files lie in it.
    _links: Links,
    computer: Computer,
}

impl Keeps {
    fn new() -> Self {
        let computer = Computer::ready();
        Self {
            _links: computer.cloud().answer_links(),
            computer,
        }
    }

    fn make(&self, name: &str, more: &[&str]) -> String {
        let made = self
            .computer
            .result(&[&["bucket", "make", name], more].concat());
        made["id"].as_str().expect("an ID").to_owned()
    }

    /// Everything of this kind that is not gone.
    fn open(&self, what: &str) -> Vec<Value> {
        let all = self.computer.result(&[what, "ls"]);
        all["kept"].as_array().expect("a list").clone()
    }

    /// The provider's own ID of the one with this name.
    fn place(&self, what: &str, name: &str) -> String {
        let all = self.open(what);
        let one = all.iter().find(|one| one["name"] == name).expect("there");
        one["provider_id"].as_str().expect("an ID").to_owned()
    }

    /// The names of the files that lie in the bucket with this name.
    fn files(&self, bucket: &str) -> Vec<String> {
        let files = self
            .computer
            .cloud()
            .files_in(&self.place("bucket", bucket));
        files.into_keys().collect()
    }

    /// What anyrig counts as open is exactly what the provider holds, each with its proof here.
    #[track_caller]
    fn agrees(&self) {
        let mut open = Vec::new();
        for what in ["bucket", "snapshot", "image"] {
            let ids = self.open(what).into_iter();
            open.extend(ids.map(|one| one["provider_id"].as_str().expect("an ID").to_owned()));
        }
        let mut held = self.computer.cloud().kept_left();
        open.sort();
        held.sort();
        assert_eq!(open, held);
        let proofs = fs::read_dir(self.computer.home().join("kept"));
        let proofs = proofs.map_or(0, Iterator::count);
        assert_eq!(proofs, open.len(), "one proof for each");
    }

    /// Something new is made, which first settles what a program left halfway.
    fn settles(&self) -> Value {
        let made = self.computer.result(&["bucket", "make", "after"]);
        let id = made["id"].as_str().expect("an ID");
        self.computer.result(&["bucket", "rm", id]);
        made
    }

    /// A file in the person's folder.
    fn write(&self, path: &str, text: &str) -> String {
        let file = self.here(path);
        fs::create_dir_all(file.parent().expect("a folder")).expect("made");
        fs::write(&file, text).expect("written");
        file.to_str().expect("text").to_owned()
    }

    /// One that goes in two pieces.
    fn write_large(&self, path: &str) -> String {
        let name = self.write(path, "begin");
        let file = fs::File::options().write(true).open(&name).expect("open");
        file.set_len(LARGE).expect("longer");
        name
    }

    fn here(&self, path: &str) -> PathBuf {
        self.computer.dir.path().join("user").join(path)
    }
}

/// Presses Ctrl+C once, and lets the program go on from its step as soon as it says that it has heard it.
fn interrupt(mut paused: Paused) -> std::process::Output {
    let id = Pid::from_child(&paused.process);
    kill_process(id, Signal::INT).expect("sent");
    let mut line = Vec::new();
    let said = paused.process.stderr.as_mut().expect("piped");
    while !line.ends_with(b"\n") {
        let mut byte = [0];
        said.read_exact(&mut byte).expect("a line");
        line.extend(byte);
    }
    let line = String::from_utf8_lossy(&line).into_owned();
    assert!(line.contains("breaking the copy off"), "{line}");
    paused.finish()
}
