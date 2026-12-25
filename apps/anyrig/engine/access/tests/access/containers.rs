//! The first process of a container, which runs here for real over a folder of its own. The provider's two calls,
//! `sshd` and `sleep` are small programs that write down that they ran.

use std::{
    fs,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyrig_access::container_boot;
use anyrig_provider_contract::{Inside, Keys};
use anyrig_types::id::RecordId;
use jiff::{SignedDuration, Timestamp};
use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};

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
        ] {
            let path = root.join("bin").join(name);
            fs::write(&path, format!("#!/bin/sh\n{text}\n")).expect("written");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("set");
        }
        Self {
            root,
            first: None,
            _dir: dir,
        }
    }

    /// Starts it with this end in its words, as the provider does at each start of it.
    fn start(&mut self, end: Timestamp) {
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

    fn has(&self, what: &str) -> bool {
        self.calls().iter().any(|call| call == what)
    }

    fn wait_for(&self, what: &str) {
        let began = Instant::now();
        while !self.has(what) {
            assert!(
                began.elapsed() < Duration::from_secs(20),
                "no {what}: {:?}",
                self.calls()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        Path::new(&self.root).join("etc/anyrig").join(name)
    }
}

fn from_now(seconds: i64) -> Timestamp {
    Timestamp::now() + SignedDuration::from_secs(seconds)
}

#[test]
fn ssh_opens_after_the_test_of_the_end_and_the_end_comes_at_its_time() {
    let mut container = Container::new();
    let end = from_now(4);
    container.start(end);
    container.wait_for("ssh");
    assert_eq!(container.calls()[..2], ["test", "ssh"]);
    assert!(!container.has("end"));
    container.wait_for("end");
    assert!(Timestamp::now().as_second() >= end.as_second());
}

#[test]
fn without_a_good_test_ssh_never_opens_and_the_end_is_called() {
    let mut container = Container::new();
    fs::write(container.root.join("refuses"), "").expect("written");
    container.start(from_now(3600));
    container.wait_for("end");
    assert!(!container.has("ssh"), "{:?}", container.calls());
}

/// The words of the start never change, and the end may have been moved since, so the file wins.
#[test]
fn a_later_start_goes_by_the_file_and_not_by_the_words() {
    let mut container = Container::new();
    container.start(from_now(3600));
    container.wait_for("ssh");
    container.stop();
    fs::remove_file(container.root.join("calls")).expect("removed");
    let past = from_now(-5).as_second();
    fs::write(container.file("end"), format!("{past}\n")).expect("written");
    container.start(from_now(3600));
    container.wait_for("end");
    assert!(!container.has("ssh"), "{:?}", container.calls());
}

/// A host's network can come up after its containers.
#[test]
fn a_later_start_without_an_answer_keeps_the_server_until_its_end() {
    let mut container = Container::new();
    container.start(from_now(3600));
    container.wait_for("ssh");
    container.stop();
    fs::remove_file(container.root.join("calls")).expect("removed");
    fs::write(container.root.join("refuses"), "").expect("written");
    container.start(from_now(3600));
    container.wait_for("ssh");
    container.wait_for("test");
    thread::sleep(Duration::from_secs(1));
    assert!(!container.has("end"), "{:?}", container.calls());
    let past = from_now(-5).as_second();
    fs::write(container.file("end"), format!("{past}\n")).expect("written");
    container.wait_for("end");
}

#[test]
fn a_file_that_holds_no_one_moment_means_that_the_time_is_over() {
    let later = from_now(3600).as_second();
    for wrong in [
        String::new(),
        "soon\n".to_owned(),
        format!("{later}\n{later}\n"),
        format!("-{later}\n"),
        format!("{later}000\n"),
    ] {
        let mut container = Container::new();
        container.start(from_now(3600));
        container.wait_for("ssh");
        assert!(!container.has("end"));
        fs::write(container.file("end"), &wrong).expect("written");
        container.wait_for("end");
    }
}

#[test]
fn a_moved_end_holds_from_the_next_look_on() {
    let mut container = Container::new();
    container.start(from_now(4));
    container.wait_for("ssh");
    let later = from_now(3600).as_second();
    fs::write(container.file("end.new"), format!("{later}\n")).expect("written");
    fs::rename(container.file("end.new"), container.file("end")).expect("moved");
    thread::sleep(Duration::from_secs(5));
    assert!(!container.has("end"), "{:?}", container.calls());
    let timer = container.root.join("run/anyrig/timer");
    let timer = fs::read_to_string(timer).expect("what it goes by");
    assert_eq!(timer.split(' ').nth(2), Some(&*later.to_string()));
}
