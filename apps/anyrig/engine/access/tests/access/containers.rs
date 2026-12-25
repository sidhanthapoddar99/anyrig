//! The first process of a container, which runs here for real over a folder of its own. The provider's two calls,
//! `sshd` and `sleep` are small programs that write down that they ran, and `date` tells the time of the test.

use std::{
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyrig_access::container_boot;
use anyrig_provider_contract::{Inside, Keys};
use anyrig_types::id::RecordId;
use jiff::Timestamp;
use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};

use crate::rig::{NEVER, put_program};

/// What the clock in a container says at the start of a test. It stands still until the test moves it, so however slow
/// this computer is, no time passes in there.
const NOW: i64 = 1_800_000_000;

struct Container {
    root: PathBuf,
    first: Option<Child>,
    _dir: tempfile::TempDir,
}

impl Drop for Container {
    fn drop(&mut self) {
        self.stop();
    }
}

fn server() -> RecordId {
    RecordId::from_parts(1, [1; 10])
}

impl Container {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let root = dir.path().to_owned();
        for folder in ["bin", "etc/ssh", "etc/ssl/certs", "run", "root"] {
            fs::create_dir_all(root.join(folder)).expect("a folder");
        }
        fs::write(root.join("etc/ssl/certs/ca-certificates.crt"), "").expect("written");
        let says = |what: &str| format!("echo {what} >>'{}/calls'", root.display());
        for (name, text) in [
            ("sshd", says("ssh")),
            ("curl", says("curl")),
            ("apt-get", says("install")),
            // The process looks often, so that a test waits for less.
            ("sleep", "exec /bin/sleep 0.05".to_owned()),
            ("date", format!("cat '{}/now'", root.display())),
        ] {
            let path = root.join("bin").join(name);
            put_program(&path, &format!("#!/bin/sh\n{text}\n"));
        }
        let container = Self {
            root,
            first: None,
            _dir: dir,
        };
        container.set_clock(NOW);
        container
    }

    fn set_clock(&self, second: i64) {
        self.replace(&self.root.join("now"), second);
    }

    /// Moves the end, as anyrig does it over ssh.
    fn move_end(&self, second: i64) {
        self.replace(&self.file("end"), second);
    }

    fn replace(&self, path: &Path, second: i64) {
        let new = self.root.join("replaces");
        fs::write(&new, format!("{second}\n")).expect("written");
        fs::rename(new, path).expect("in one step");
    }

    /// Waits until the process has looked at the end at this second or later, and gives the end that it goes by.
    fn looks_at(&self, second: i64) -> i64 {
        let timer = self.root.join("run/anyrig/timer");
        let mut goes_by = None;
        self.wait(&format!("look at {second}"), || {
            let said = fs::read_to_string(&timer).unwrap_or_default();
            let said: Vec<i64> = said.split_whitespace().flat_map(str::parse).collect();
            if let [_, at, end, _] = said[..]
                && at >= second
            {
                goes_by = Some(end);
            }
            goes_by.is_some()
        });
        goes_by.expect("it has looked")
    }

    /// Starts it with this end in its words, as the provider does at each start of it.
    fn start(&mut self, end: i64) {
        let end = Timestamp::from_second(end).expect("a time");
        let key = self.root.join("first-key");
        if !key.exists() {
            let mut make = Command::new("ssh-keygen");
            make.args(["-q", "-t", "ed25519", "-N", "", "-C", "", "-f"])
                .arg(&key);
            assert!(make.status().expect("ssh-keygen starts").success());
        }
        let keys = Keys {
            login: "ssh-ed25519 AAAA anyrig".to_owned(),
            host: fs::read_to_string(key).expect("read"),
        };
        let root = self.root.display().to_string();
        let text = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
        let inside = Inside {
            test: text(format!(
                "echo test >>'{root}/calls'\n[ ! -e '{root}/refuses' ]"
            )),
            end: text(format!("echo end >>'{root}/calls'")),
        };
        let mut boot = container_boot(&server(), &keys, Some((end, inside)));
        for folder in ["/etc/", "/run/", "/root/"] {
            boot = boot.replace(folder, &format!("{root}{folder}"));
        }
        let path = format!("PATH={root}/bin:");
        let boot = boot.replacen("PATH=", &path, 1);
        let mut sh = Command::new("sh");
        sh.args(["-c", &boot]).stdin(Stdio::null());
        sh.stdout(Stdio::null()).stderr(Stdio::null());
        sh.process_group(0);
        self.first = Some(sh.spawn().expect("sh starts"));
    }

    /// Ends it with everything that it has started, as the end of a container does. What it left behind could write
    /// down a call after this.
    fn stop(&mut self) {
        if let Some(mut first) = self.first.take() {
            let group = Pid::from_child(&first);
            let _ = kill_process_group(group, Signal::KILL);
            let _ = first.wait();
            while test_kill_process_group(group).is_ok() {
                thread::sleep(Duration::from_millis(1));
            }
        }
    }

    fn calls(&self) -> Vec<String> {
        let calls = fs::read_to_string(self.root.join("calls")).unwrap_or_default();
        calls.lines().map(str::to_owned).collect()
    }

    fn count(&self, what: &str) -> usize {
        self.calls().iter().filter(|call| *call == what).count()
    }

    fn has(&self, what: &str) -> bool {
        self.count(what) > 0
    }

    fn wait_for(&self, what: &str) {
        self.wait(what, || self.has(what));
    }

    fn wait(&self, what: &str, mut is_so: impl FnMut() -> bool) {
        let began = Instant::now();
        while !is_so() {
            assert!(began.elapsed() < NEVER, "no {what}: {:?}", self.calls());
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        Path::new(&self.root).join("etc/anyrig").join(name)
    }
}

#[test]
fn ssh_opens_after_the_test_of_the_end_and_the_end_comes_at_its_time() {
    let mut container = Container::new();
    let end = NOW + 3600;
    container.start(end);
    container.wait_for("ssh");
    assert_eq!(container.calls()[..2], ["test", "ssh"]);
    // Up to the last second before it nothing ends.
    container.set_clock(end - 1);
    assert_eq!(container.looks_at(end - 1), end);
    assert!(!container.has("end"), "{:?}", container.calls());
    container.set_clock(end);
    container.wait_for("end");
}

#[test]
fn without_a_good_test_ssh_never_opens_and_the_end_is_called() {
    let mut container = Container::new();
    fs::write(container.root.join("refuses"), "").expect("written");
    container.start(NOW + 3600);
    container.wait_for("end");
    assert!(!container.has("ssh"), "{:?}", container.calls());
}

/// The words of the start never change, and the end may have been moved since, so the file wins.
#[test]
fn a_later_start_goes_by_the_file_and_not_by_the_words() {
    let mut container = Container::new();
    container.start(NOW + 3600);
    container.wait_for("ssh");
    container.stop();
    fs::remove_file(container.root.join("calls")).expect("removed");
    container.move_end(NOW - 5);
    container.start(NOW + 3600);
    container.wait_for("end");
    assert!(!container.has("ssh"), "{:?}", container.calls());
}

/// A host's network can come up after its containers.
#[test]
fn a_later_start_without_an_answer_keeps_the_server_until_its_end() {
    let mut container = Container::new();
    container.start(NOW + 3600);
    container.wait_for("ssh");
    container.stop();
    fs::remove_file(container.root.join("calls")).expect("removed");
    fs::write(container.root.join("refuses"), "").expect("written");
    container.start(NOW + 3600);
    container.wait_for("ssh");
    // It asks again each minute, and goes on for longer than a first boot, which gives up after six answers.
    for (minute, before) in (1..=8).zip(1..) {
        container.set_clock(NOW + minute * 60);
        container.wait("next test", || container.count("test") > before);
    }
    container.looks_at(NOW + 8 * 60);
    assert!(!container.has("end"), "{:?}", container.calls());
    container.move_end(NOW - 5);
    container.wait_for("end");
}

#[test]
fn a_file_that_holds_no_one_moment_means_that_the_time_is_over() {
    let later = NOW + 3600;
    for wrong in [
        String::new(),
        "soon\n".to_owned(),
        format!("{later}\n{later}\n"),
        format!("-{later}\n"),
        format!("{later}000\n"),
    ] {
        let mut container = Container::new();
        container.start(later);
        container.wait_for("ssh");
        assert!(!container.has("end"));
        fs::write(container.file("end"), &wrong).expect("written");
        container.wait_for("end");
    }
}

#[test]
fn a_moved_end_holds_from_the_next_look_on() {
    let mut container = Container::new();
    let (first, later) = (NOW + 3600, NOW + 7200);
    container.start(first);
    container.wait_for("ssh");
    assert_eq!(container.looks_at(NOW), first);
    container.move_end(later);
    // The first one is over by now.
    container.set_clock(first + 1);
    assert_eq!(container.looks_at(first + 1), later);
    assert!(!container.has("end"), "{:?}", container.calls());
}
