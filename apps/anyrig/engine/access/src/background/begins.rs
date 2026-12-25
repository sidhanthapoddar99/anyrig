//! How a job begins on a busy server. The script runs here as it does there, in a home of its own.

use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use super::LAUNCH;
use crate::script;

/// The script that begins a job waits some seconds for the shell beside it, and then says that nobody knows. The job
/// can still begin after that, and whoever asks again hears that it runs. It has to save its work like any other.
#[test]
fn a_job_that_begins_later_than_somebody_waits_for_saves_its_work_too() {
    let home = tempfile::tempdir().expect("a folder");
    let at = |name: &str| -> PathBuf { home.path().join(name) };
    let job = at(".anyrig/jobs/one");
    for folder in [at("bin"), job.join("save")] {
        fs::create_dir_all(folder).expect("made");
    }
    let (called, goes) = (at("called"), at("goes"));
    let save = format!("echo \"$2\" >>'{}'\n", called.display());
    fs::write(job.join("save/save.sh"), save).expect("written");
    let path = std::env::var("PATH").unwrap_or_default();
    let held = format!(
        "while [ ! -e '{}' ]; do /bin/sleep 0.01; done\nPATH='{path}' exec setsid \"$@\"",
        goes.display()
    );
    for (name, text) in [
        ("setsid", held.as_str()),
        ("sleep", "exec /bin/sleep 0.001"),
    ] {
        let file = at("bin").join(name);
        fs::write(&file, format!("#!/bin/sh\n{text}\n")).expect("written");
        fs::set_permissions(file, fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    let script = format!(
        "id=one\nsaved=0\nbegins={}\n{LAUNCH}",
        script::word(&script::knows_birth())
    );
    let launch = || {
        let mut shell = Command::new("sh");
        shell.args(["-c", &script, "anyrig", "true"]);
        shell.current_dir(home.path()).env("HOME", home.path());
        shell.env("PATH", format!("{}:{path}", at("bin").display()));
        let output = shell.output().expect("sh starts");
        String::from_utf8(output.stdout).expect("text")
    };
    assert_eq!(launch(), "unknown\n");
    fs::write(goes, "").expect("written");
    let wait = |what: &str, is_there: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(20);
        while !is_there() {
            assert!(Instant::now() < end, "{what} never came");
            thread::sleep(Duration::from_millis(5));
        }
    };
    wait("its beginning", &|| job.join("pid").exists());
    assert!(launch().starts_with("begun "), "it begins once");
    let says = |word: &str| {
        let text = fs::read_to_string(&called).unwrap_or_default();
        text.lines().any(|line| line == word)
    };
    wait("its last word for the bucket", &|| says("ended"));
    wait("what saves its work", &|| says("loop"));
}
