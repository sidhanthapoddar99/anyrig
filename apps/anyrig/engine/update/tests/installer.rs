//! `install.sh` against a folder of releases, into a folder of its own. No test here uses the network
//! or the real home.
#![cfg(unix)]

mod releases;

use releases::{Releases, script};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

struct Computer {
    home: TempDir,
}

impl Computer {
    fn new() -> Self {
        Self {
            home: TempDir::new().expect("a folder"),
        }
    }

    fn program(&self) -> PathBuf {
        self.home.path().join(".local/bin/anyrig")
    }

    fn install(&self, releases: &Releases, args: &[&str]) -> Output {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
        Command::new("sh")
            .arg(repo.join("install.sh"))
            .args(args)
            .env("HOME", self.home.path())
            .env("ANYRIG_HOME", self.home.path().join("anyrig-home"))
            .env("ANYRIG_RELEASES", releases.path())
            .env_remove("INSTALL_DIR")
            .env_remove("INSTALL_VERSION")
            .output()
            .expect("sh starts")
    }

    fn holds(&self, version: &str) {
        let text = fs::read_to_string(self.program()).expect("the program");
        assert_eq!(text, script(version));
    }
}

fn said(done: &Output) -> String {
    let all = [&done.stdout[..], &done.stderr[..]].concat();
    String::from_utf8_lossy(&all).into_owned()
}

fn works(done: &Output) -> String {
    let said = said(done);
    assert!(done.status.success(), "{said}");
    said
}

fn fails(done: &Output) -> String {
    let said = said(done);
    assert!(!done.status.success(), "{said}");
    said
}

#[test]
fn the_newest_version_is_installed_and_a_second_run_changes_nothing() {
    let mut releases = Releases::new();
    releases.add("0.9.0");
    releases.add("0.10.0");
    releases.add_for_another_system("0.11.0");
    let computer = Computer::new();
    let first = works(&computer.install(&releases, &[]));
    assert!(first.contains("Installed anyrig 0.10.0"), "{first}");
    computer.holds("0.10.0");
    let before = fs::metadata(computer.program()).expect("it").modified();
    let second = works(&computer.install(&releases, &[]));
    assert!(second.contains("Nothing changed"), "{second}");
    let after = fs::metadata(computer.program()).expect("it").modified();
    assert_eq!(before.expect("a time"), after.expect("a time"));
}

#[test]
fn a_named_version_goes_to_the_named_folder_and_is_pinned() {
    let mut releases = Releases::new();
    releases.add("0.1.0");
    releases.add("0.2.0");
    let computer = Computer::new();
    let folder = computer.home.path().join("my tools");
    let dir = folder.display().to_string();
    let done = computer.install(&releases, &["--version", "v0.1.0", "--dir", &dir]);
    works(&done);
    let text = fs::read_to_string(folder.join("anyrig")).expect("the program");
    assert_eq!(text, script("0.1.0"));
    let asked = fs::read_to_string(folder.join("anyrig.asked")).expect("the pin");
    assert_eq!(asked, "update --pin 0.1.0\n");
    assert!(!computer.program().exists());
}

#[test]
fn a_wrong_checksum_installs_nothing() {
    let mut releases = Releases::new();
    releases.add("0.1.0");
    let computer = Computer::new();
    works(&computer.install(&releases, &[]));
    releases.add("0.2.0");
    releases.spoil("0.2.0");
    let refused = fails(&computer.install(&releases, &[]));
    assert!(refused.contains("does not match its checksum"), "{refused}");
    computer.holds("0.1.0");
    let empty = Computer::new();
    fails(&empty.install(&releases, &[]));
    assert!(!empty.program().exists());
}

#[test]
fn a_failed_download_or_a_program_that_does_not_start_leaves_the_old_one() {
    let mut releases = Releases::new();
    releases.add("0.1.0");
    let computer = Computer::new();
    works(&computer.install(&releases, &[]));
    releases.add("0.2.0");
    releases.lose_the_file("0.2.0");
    fails(&computer.install(&releases, &[]));
    releases.add_holding("0.3.0", "#!/bin/sh\nexit 3\n");
    fails(&computer.install(&releases, &[]));
    computer.holds("0.1.0");
    let left = fs::read_dir(computer.program().parent().expect("a folder"));
    assert_eq!(left.expect("the folder").count(), 1, "nothing else is left");
}

#[test]
fn what_is_no_version_and_no_release_is_refused() {
    let mut releases = Releases::new();
    releases.add("0.1.0");
    let computer = Computer::new();
    for wrong in ["latest", "0.9.0", "0.1", "../0.1.0"] {
        fails(&computer.install(&releases, &["--version", wrong]));
    }
    assert!(!computer.program().exists());
}
