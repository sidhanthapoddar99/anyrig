//! The update against a folder of releases. No test here uses the network.
#![cfg(unix)]

mod releases;

use anyrig_update::{Error, Outcome, Progress, Source, State, look, remove, update};
use releases::{Releases, script, write_program};
use semver::Version;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use tempfile::TempDir;

/// A folder with anyrig 0.1.0 in it.
struct Installed {
    dir: TempDir,
    program: PathBuf,
}

impl Installed {
    fn new() -> Self {
        let dir = TempDir::new().expect("a folder");
        let program = dir.path().join("anyrig");
        write_program(&program, &script("0.1.0"));
        Self { dir, program }
    }

    fn update(&self, releases: &Releases, state: &State) -> Result<Outcome, Error> {
        let source = Source::at(&releases.path().display().to_string());
        let current = Version::new(0, 1, 0);
        update(&source, state, &current, &self.program, Progress::Quiet)
    }

    fn holds(&self, version: &str) {
        let text = fs::read_to_string(&self.program).expect("the program");
        assert_eq!(text, script(version));
        let names: Vec<_> = fs::read_dir(self.dir.path())
            .expect("the folder")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        assert_eq!(names, ["anyrig"], "nothing else is left in the folder");
    }
}

fn pinned(version: Version) -> State {
    State {
        pinned: Some(version),
        ..State::default()
    }
}

#[test]
fn the_newest_release_takes_the_programs_place_and_keeps_its_permissions() {
    let mut releases = Releases::new();
    releases.add("0.2.0");
    releases.add("0.10.0");
    releases.add_for_another_system("0.11.0");
    let installed = Installed::new();
    fs::set_permissions(&installed.program, fs::Permissions::from_mode(0o700)).expect("a mode");
    let done = installed.update(&releases, &State::default());
    let to = Version::new(0, 10, 0);
    let from = Version::new(0, 1, 0);
    assert_eq!(done.expect("updated"), Outcome::Updated { from, to });
    installed.holds("0.10.0");
    let mode = fs::metadata(&installed.program).expect("it").permissions();
    assert_eq!(mode.mode() & 0o777, 0o700);
}

#[test]
fn a_second_run_changes_nothing_and_no_run_goes_back() {
    let mut releases = Releases::new();
    releases.add("0.0.9");
    let installed = Installed::new();
    let state = State::default();
    assert_eq!(
        installed.update(&releases, &state).expect("ran"),
        Outcome::Newest
    );
    releases.add("0.1.0");
    assert_eq!(
        installed.update(&releases, &state).expect("ran"),
        Outcome::Newest
    );
    installed.holds("0.1.0");
}

#[test]
fn a_pinned_version_stays_until_the_pin_goes() {
    let mut releases = Releases::new();
    releases.add("0.2.0");
    let installed = Installed::new();
    let mut state = pinned(Version::new(0, 1, 0));
    assert_eq!(
        installed.update(&releases, &state).expect("ran"),
        Outcome::Pinned
    );
    installed.holds("0.1.0");
    state.pinned = None;
    installed.update(&releases, &state).expect("updated");
    installed.holds("0.2.0");
}

#[test]
fn a_pin_can_go_back_to_an_older_version() {
    let mut releases = Releases::new();
    releases.add("0.0.9");
    releases.add("0.2.0");
    let installed = Installed::new();
    let state = pinned(Version::new(0, 0, 9));
    installed.update(&releases, &state).expect("updated");
    installed.holds("0.0.9");
}

#[test]
fn a_wrong_checksum_installs_nothing() {
    let mut releases = Releases::new();
    releases.add("0.2.0");
    releases.spoil("0.2.0");
    let installed = Installed::new();
    let error = installed.update(&releases, &State::default());
    let error = error.expect_err("refused");
    assert!(matches!(error, Error::Mismatch(_)), "{error}");
    installed.holds("0.1.0");
}

#[test]
fn a_failed_download_leaves_the_old_program() {
    let mut releases = Releases::new();
    releases.add("0.2.0");
    releases.lose_the_file("0.2.0");
    let installed = Installed::new();
    let error = installed.update(&releases, &State::default());
    let error = error.expect_err("no file");
    assert!(matches!(error, Error::Unreadable { .. }), "{error}");
    installed.holds("0.1.0");
}

#[test]
fn a_program_that_does_not_start_or_says_another_version_is_not_installed() {
    for wrong in ["#!/bin/sh\nexit 3\n".to_owned(), script("0.3.0")] {
        let mut releases = Releases::new();
        releases.add_holding("0.2.0", &wrong);
        let installed = Installed::new();
        let error = installed.update(&releases, &State::default());
        let error = error.expect_err("refused");
        assert!(matches!(error, Error::Mismatch(_)), "{error}");
        installed.holds("0.1.0");
    }
}

#[test]
fn a_version_that_was_never_released_is_named_as_such() {
    let releases = Releases::new();
    let installed = Installed::new();
    for state in [State::default(), pinned(Version::new(0, 9, 0))] {
        let error = installed.update(&releases, &state).expect_err("none");
        assert!(matches!(error, Error::NoRelease(_)), "{error}");
    }
    installed.holds("0.1.0");
}

#[test]
fn a_link_to_the_program_stays_a_link() {
    let mut releases = Releases::new();
    releases.add("0.2.0");
    let mut installed = Installed::new();
    let links = TempDir::new().expect("a folder");
    let link = links.path().join("anyrig");
    std::os::unix::fs::symlink(&installed.program, &link).expect("a link");
    let program = std::mem::replace(&mut installed.program, link.clone());
    installed.update(&releases, &State::default()).expect("ran");
    assert!(link.symlink_metadata().expect("it").is_symlink());
    installed.program = program;
    installed.holds("0.2.0");
}

#[test]
fn a_look_finds_the_newest_and_a_silent_server_is_an_error() {
    let mut releases = Releases::new();
    let source = Source::at(&releases.path().display().to_string());
    assert_eq!(look(&source).expect("looked"), None);
    releases.add("0.2.0");
    assert_eq!(look(&source).expect("looked"), Some(Version::new(0, 2, 0)));
    let port = {
        let gone = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        gone.local_addr().expect("its address").port()
    };
    let error = look(&Source::at(&format!("http://127.0.0.1:{port}"))).expect_err("no server");
    assert!(matches!(error, Error::Unreadable { .. }), "{error}");
}

#[test]
fn only_the_program_itself_is_removed() {
    let installed = Installed::new();
    let other = installed.dir.path().join("notes.txt");
    fs::write(&other, "mine").expect("a file");
    assert!(remove(&other).is_err());
    assert!(remove(installed.dir.path()).is_err());
    remove(&installed.program).expect("removed");
    assert!(!installed.program.exists() && other.exists());
}
