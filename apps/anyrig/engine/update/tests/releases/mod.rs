//! A folder laid out as the releases are, with small shell scripts in the place of the program.

use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

pub(crate) struct Releases {
    root: TempDir,
    listed: Vec<String>,
}

impl Releases {
    pub(crate) fn new() -> Self {
        Self {
            root: TempDir::new().expect("a folder"),
            listed: Vec::new(),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        self.root.path()
    }

    /// Adds a good release.
    pub(crate) fn add(&mut self, version: &str) {
        self.add_holding(version, &script(version));
    }

    /// Adds a release whose program is `program`.
    pub(crate) fn add_holding(&mut self, version: &str, program: &str) {
        let folder = self.folder(version);
        let work = TempDir::new().expect("a folder");
        write_program(&work.path().join("anyrig"), program);
        let archive = folder.join(file(version));
        let packed = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(work.path())
            .arg("anyrig")
            .status();
        assert!(packed.expect("tar").success());
        let digest = Sha256::digest(fs::read(&archive).expect("the archive"));
        let sum: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        fs::write(
            folder.join("SHA256SUMS"),
            format!("{sum}  {}\n", file(version)),
        )
        .expect("the sums");
        self.list(version, &file(version));
    }

    /// Adds a release that is listed with a file for another system alone.
    pub(crate) fn add_for_another_system(&mut self, version: &str) {
        self.list(version, &format!("anyrig-{version}-plan9-amd64.tar.gz"));
    }

    /// Changes the file after its checksum was written.
    pub(crate) fn spoil(&self, version: &str) {
        let archive = self.folder(version).join(file(version));
        let mut bytes = fs::read(&archive).expect("the archive");
        bytes.push(0);
        fs::write(archive, bytes).expect("the archive");
    }

    /// Takes the file away and keeps its checksum, as a download that fails does.
    pub(crate) fn lose_the_file(&self, version: &str) {
        fs::remove_file(self.folder(version).join(file(version))).expect("the archive");
    }

    fn folder(&self, version: &str) -> PathBuf {
        let folder = self.path().join(format!("download/v{version}"));
        fs::create_dir_all(&folder).expect("a folder");
        folder
    }

    /// The shape of GitHub's answer, on one line as GitHub sends it.
    fn list(&mut self, version: &str, file: &str) {
        let page = format!(
            "file://{}/download/v{version}/{file}",
            self.path().display()
        );
        self.listed.push(format!(
            r#"{{"url":"https://api.github.com/repos/o/r/releases/1","tag_name":"v{version}","draft":false,"prerelease":false,"assets":[{{"name":"{file}","browser_download_url":"{page}"}}],"body":"a \"tag_name\": in words, and }}"}}"#
        ));
        // GitHub gives the newest first.
        let list: Vec<_> = self.listed.iter().rev().cloned().collect();
        let text = format!("[{}]", list.join(","));
        fs::write(self.path().join("list.json"), text).expect("the list");
    }
}

/// A program that says its version, and writes down in `<itself>.asked` anything else it is asked.
pub(crate) fn script(version: &str) -> String {
    format!(
        "#!/bin/sh\ncase \"$1\" in\n  --version) echo \"anyrig {version}\" ;;\n  \
         *) printf '%s\\n' \"$*\" >> \"$0.asked\" ;;\nesac\n"
    )
}

pub(crate) fn write_program(path: &Path, text: &str) {
    fs::write(path, text).expect("a program");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("its mode");
}

/// The name of this system's file, written out here on its own, so a change in the crate alone fails.
fn file(version: &str) -> String {
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    };
    format!("anyrig-{version}-{os}-{arch}.tar.gz")
}
