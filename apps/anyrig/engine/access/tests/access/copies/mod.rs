//! Copies to a server and back. All of it stands in the test's own folder: the project here, and the home of
//! the server's user too.

mod folder;
mod pull;
mod push;
mod server;
mod tars;
mod together;

use std::{
    collections::BTreeMap,
    fs::{self, File},
    os::unix::fs::{MetadataExt, symlink},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use anyrig_access::{Ends, Fetch, Picked, Progress, Pulled, Pushed, Target};
use anyrig_base::stop::Asked;
use anyrig_types::{
    cause::{Cause, Refusal},
    record::{Body, Copy, CopyOutcome, Record},
};
use tokio::time::sleep;

use crate::rig::{NEVER, Rig, put_program};

/// A folder of this computer, and a server.
pub(crate) struct Copies {
    pub(crate) rig: Rig,
    here: tempfile::TempDir,
}

/// Everything below a folder by its path, each with what it is.
pub(crate) type Tree = BTreeMap<PathBuf, Thing>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Thing {
    Folder,
    /// Its content, and whether it can be run.
    File(Vec<u8>, bool),
    Link(PathBuf),
    Other,
}

impl Copies {
    pub(crate) async fn new() -> Self {
        Self {
            rig: Rig::new().await,
            here: tempfile::tempdir_in(anyrig_fake::temporary()).expect("a folder"),
        }
    }

    pub(crate) fn here(&self, path: &str) -> PathBuf {
        self.here.path().join(path)
    }

    /// A path in the home of the server's user. On an own server this computer has a folder of its own under
    /// `work`, and that one is meant.
    pub(crate) fn there(&self, path: &str) -> PathBuf {
        let home = self.rig.doors.home();
        match path.strip_prefix("work") {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => {
                home.join(self.app().replace("/app", rest))
            }
            _ => home.join(path),
        }
    }

    /// Where a push without a folder puts the project `app`, below the home there.
    pub(crate) fn app(&self) -> String {
        if crate::IS_OWN {
            format!("work/{}/app", self.rig.node)
        } else {
            "work/app".to_owned()
        }
    }

    /// Files of the project `app`, by their path and their content.
    pub(crate) fn write(&self, files: &[(&str, &str)]) {
        for (path, text) in files {
            write(&self.here("app").join(path), text);
        }
    }

    pub(crate) async fn push(&self) -> Result<Pushed, Refusal> {
        self.push_to(Target::default()).await
    }

    pub(crate) async fn push_to(&self, target: Target<'_>) -> Result<Pushed, Refusal> {
        self.push_with("app", target, &Asked::default()).await
    }

    pub(crate) async fn push_with(
        &self,
        from: &str,
        target: Target<'_>,
        asked: &Asked,
    ) -> Result<Pushed, Refusal> {
        let picked = Picked::of(&self.here(from))?;
        let progress = Arc::new(Progress::default());
        self.rig
            .host()
            .push(&picked, target, &progress, asked)
            .await
    }

    pub(crate) async fn pull(&self, from: &str, to: &str) -> Result<Pulled, Refusal> {
        self.pull_with(from, to, &Asked::default()).await
    }

    pub(crate) async fn pull_with(
        &self,
        from: &str,
        to: &str,
        asked: &Asked,
    ) -> Result<Pulled, Refusal> {
        let to = self.here(to);
        let fetch = Fetch {
            from: from.as_ref(),
            to: Some(&to),
            is_save: false,
        };
        let progress = Arc::new(Progress::default());
        self.rig.host().pull(fetch, &progress, asked).await
    }

    /// The records of the copies, oldest first.
    pub(crate) fn records(&self) -> Vec<(Record, Copy)> {
        let mut all = self.rig.store.list(false).expect("read").sound;
        all.sort_by_key(|record| record.created_at);
        let copy = |record: Record| match record.body.clone() {
            Body::Copy(copy) => Some((record, copy)),
            _ => None,
        };
        all.into_iter().filter_map(copy).collect()
    }

    pub(crate) fn outcomes(&self) -> Vec<Option<CopyOutcome>> {
        self.records()
            .into_iter()
            .map(|(_, copy)| copy.outcome)
            .collect()
    }

    /// What anyrig has left on the server beside the folder `app`. Only the list and the number of the folder
    /// may stay.
    pub(crate) fn assert_only_the_list_is_left(&self) {
        assert_eq!(names(&self.there("work/.app.anyrig")), Self::beside());
        let beside: Vec<_> = names(&self.there("work"));
        assert_eq!(beside, [".app.anyrig", "app"]);
    }

    /// Waits until a step that goes on there alone has come to its end.
    pub(crate) async fn ends_its_step(&self) {
        let beside = self.there("work/.app.anyrig");
        until("the end of the step", || names(&beside) == Self::beside()).await;
    }

    /// The names of what stays there. On an own server that also says who made the folder, for a later clean.
    pub(crate) const fn beside() -> &'static [&'static str] {
        if crate::IS_OWN {
            &["last", "node", "owner"]
        } else {
            &["last", "node"]
        }
    }

    /// Puts a program before the system's own one on the server. `$real` is the one that it stands for.
    pub(crate) fn program(&self, name: &str, script: &str) {
        let path = self.rig.doors.programs().join(name);
        let real = ["/usr/bin", "/bin"].map(|folder| Path::new(folder).join(name));
        let real = real
            .into_iter()
            .find(|path| path.exists())
            .unwrap_or_default();
        let text = format!("#!/bin/sh\nreal={}\n{script}\n", real.display());
        put_program(&path, &text);
    }

    pub(crate) fn no_program(&self, name: &str) {
        fs::remove_file(self.rig.doors.programs().join(name)).expect("removed");
    }
}

/// More than a link and the streams between can hold, in bytes. A copy with such a file is not through while the server
/// takes nothing, however fast this computer is.
pub(crate) const MORE_THAN_FITS: usize = 24_000_000;

pub(crate) fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    fs::write(path, text).expect("written");
}

pub(crate) fn names(folder: &Path) -> Vec<String> {
    let all = fs::read_dir(folder).expect("a folder");
    let mut names: Vec<_> = all
        .map(|one| {
            one.expect("read")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

pub(crate) fn tree(folder: &Path) -> Tree {
    let mut all = Tree::new();
    let mut open = vec![folder.to_owned()];
    while let Some(next) = open.pop() {
        for one in fs::read_dir(&next).expect("a folder") {
            let path = one.expect("read").path();
            let its = fs::symlink_metadata(&path).expect("it is there");
            let thing = if its.is_dir() {
                open.push(path.clone());
                Thing::Folder
            } else if its.is_symlink() {
                Thing::Link(fs::read_link(&path).expect("read"))
            } else if its.is_file() {
                Thing::File(fs::read(&path).expect("read"), its.mode() & 0o100 != 0)
            } else {
                Thing::Other
            };
            let name = path.strip_prefix(folder).expect("below it").to_owned();
            all.insert(name, thing);
        }
    }
    all
}

/// Sets the time of a file to so many seconds after 1970.
pub(crate) fn set_time(path: &Path, seconds: u64) {
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    let file = File::options().write(true).open(path).expect("open");
    file.set_modified(time).expect("set");
}

pub(crate) fn time(path: &Path) -> i64 {
    fs::symlink_metadata(path).expect("it is there").mtime()
}

pub(crate) fn text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub(crate) fn link(to: &str, at: &Path) {
    symlink(to, at).expect("a link");
}

pub(crate) fn assert_cause<T: std::fmt::Debug>(
    result: Result<T, Refusal>,
    cause: Cause,
) -> Refusal {
    let refusal = result.expect_err("refused");
    assert_eq!(refusal.cause, cause, "{refusal:?}");
    refusal
}

/// Whether copies ended whole or broken off, as the records say it.
pub(crate) const WHOLE: Option<CopyOutcome> = Some(CopyOutcome::Whole);
pub(crate) const BROKEN: Option<CopyOutcome> = Some(CopyOutcome::BrokenOff);

impl Copies {
    /// One whole copy, and then a change to every file here.
    pub(crate) async fn with_a_copy() -> Self {
        let copies = Self::new().await;
        copies.write(&[("a", "one"), ("b/c", "one"), ("gone", "one")]);
        copies.push().await.expect("pushed");
        copies.write(&[("a", "two"), ("b/c", "two"), ("new", "two")]);
        fs::remove_file(copies.here("app/gone")).expect("removed");
        copies
    }

    /// The copy before is still there, all of it.
    pub(crate) fn assert_the_last_one_stands(&self, what: &str) {
        let there = self.there("work/app");
        assert_eq!(names(&there), ["a", "b", "gone"], "{what}");
        for name in ["a", "b/c", "gone"] {
            assert_eq!(text(&there.join(name)), "one", "{what}");
        }
    }

    pub(crate) fn assert_the_new_one_stands(&self, what: &str) {
        assert_eq!(
            tree(&self.there("work/app")),
            tree(&self.here("app")),
            "{what}"
        );
        self.assert_only_the_list_is_left();
    }

    /// The server's `tar` with this many bytes of the stream, and then the end of it.
    pub(crate) fn cut_after(&self, bytes: usize) {
        self.program(
            "tar",
            &format!("head -c {bytes} | \"$real\" \"$@\"; cat >/dev/null"),
        );
    }

    pub(crate) async fn run(
        &self,
        folder: Option<&str>,
    ) -> Result<String, anyrig_types::cause::Refusal> {
        let asked = Asked::default();
        let ran = self
            .rig
            .run_with(&["pwd"], folder, Ends::default(), &asked)
            .await?;
        assert_eq!(ran.exit_code, 0);
        Ok(text(&ran.stdout).trim_end().to_owned())
    }
}

pub(crate) async fn until(what: &str, is_so: impl Fn() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < NEVER, "never: {what}");
        sleep(Duration::from_millis(2)).await;
    }
}
