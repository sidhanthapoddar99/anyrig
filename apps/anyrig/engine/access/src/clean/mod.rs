//! Deleting the folders that pushes made on an own server. A server that is never ended fills up otherwise.
//!
//! Only a folder that anyrig made is ever deleted, and never one in use. Its own things beside it say who made it:
//! which computer, on which server, under which real path, and which folder on the disk it was. A copy of them or
//! a link gives no right to anything.
//!
//! A delete takes the same place as a push that moves files, `placing`. So the two never meet, no command begins
//! in a folder that is going, and whoever finds a delete that broke off goes on with it.

mod delete;

use anyrig_types::{
    cause::{Cause, Refusal},
    record::{Body, Record},
    words::clean,
};
use jiff::Timestamp;

use crate::{
    Host,
    copy::place::COMMON,
    script::{self, word},
};

const RULES: &str = include_str!("rules.sh");
const LOOK: &str = include_str!("look.sh");
/// The first line of the file that says who made a folder.
const OWNER: &str = "anyrig-folder 1";
/// The longest name of a folder that a disk takes.
const LONGEST: usize = 255;

/// A folder on an own server under this computer's own one there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    /// The whole path there.
    pub path: String,
    /// Why it stays. Nothing when it may go.
    pub stays: Option<Kept>,
    pub kib: Option<u64>,
    pub pushed_at: Option<Timestamp>,
    /// It holds more files than the last push has put there. They go with it.
    pub has_more: bool,
}

/// Why a folder stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// No push of this computer has made it, or it is another folder by now.
    NotOurs,
    Link,
    /// It belongs to another user there.
    NotYours,
    /// A push moves files there, or a delete goes on.
    Busy,
    /// A run of this computer is open in it.
    Run,
    /// A process works in it, or nobody can tell whether one does.
    Used,
    /// Another disk is mounted in it.
    Disk,
    /// It is not there.
    Gone,
}

/// What became of one folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cleaned {
    pub name: String,
    pub path: String,
    /// Why it is still there. Nothing when it is gone.
    pub problem: Option<Refusal>,
}

impl Kept {
    /// The reason, for a person.
    pub const fn says(self) -> &'static str {
        match self {
            Self::NotOurs => "no push of this computer has made it",
            Self::Link => "it is a link",
            Self::NotYours => "it belongs to another user there",
            Self::Busy => "files are being moved there",
            Self::Run => "a command of anyrig still runs in it",
            Self::Used => "a program works in it, or nobody can tell",
            Self::Disk => "another disk is mounted in it",
            Self::Gone => "it is not there",
        }
    }

    fn of(word: &str) -> Option<Self> {
        Some(match word {
            "link" => Self::Link,
            "not-yours" => Self::NotYours,
            "placing" => Self::Busy,
            "used" => Self::Used,
            "disk" => Self::Disk,
            "gone" => Self::Gone,
            "may-go" => return None,
            // Whatever else it says gives no right to delete anything.
            _ => Self::NotOurs,
        })
    }
}

/// Whether this is the name of a folder and no way elsewhere.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= LONGEST
        && !name.starts_with('-')
        && !matches!(name, "." | "..")
        && !name.contains('/')
        && !name.chars().any(char::is_control)
}

impl Host<'_> {
    /// What a push writes beside a folder that it makes on an own server, for a later clean.
    pub(crate) fn owner_text(&self, folder: &str) -> Option<String> {
        if !self.is_own() || folder.chars().any(char::is_control) {
            return None;
        }
        let name = folder.rsplit('/').next().unwrap_or_default();
        Some(format!(
            "{OWNER}\n{}\n{}\n{name}\n{folder}\n",
            self.node, self.record.id
        ))
    }

    /// The folders with these names under this computer's own one there, or all of them. It changes nothing.
    pub async fn folders(&self, names: &[String]) -> Result<Vec<Folder>, Refusal> {
        let (work, mut folders) = self.ask_folders(names).await?;
        if !names.is_empty() {
            return Ok(folders);
        }
        // A delete may have come to its end before anybody wrote that down. Then only the record of the push still
        // names the folder, and commands would go on looking for it.
        let mut missing: Vec<_> = self
            .pushes_that_stand()?
            .into_iter()
            .filter(|(_, copy)| copy.ended_at.is_some())
            .filter_map(|(_, copy)| {
                Some(copy.to.strip_prefix(&work)?.strip_prefix('/')?.to_owned())
            })
            .filter(|name| is_name(name) && !folders.iter().any(|folder| folder.name == *name))
            .collect();
        missing.sort();
        missing.dedup();
        if !missing.is_empty() {
            folders.extend(self.ask_folders(&missing).await?.1);
        }
        Ok(folders)
    }

    /// The same as the server says it, with the real path of this computer's own folder there.
    async fn ask_folders(&self, names: &[String]) -> Result<(String, Vec<Folder>), Refusal> {
        self.end()?;
        for name in names {
            if !is_name(name) {
                return Err(Refusal::new(
                    Cause::Usage,
                    format!("{:?} is no name of a folder", clean(name)),
                    "Name a folder by its name alone, without a path. Without a name all of them are meant",
                ));
            }
        }
        let Some(work) = self.work_folder() else {
            return Err(Refusal::new(
                Cause::Unsupported,
                "Only your own servers are cleaned. A rented one goes with all its folders",
                "End it when you are done: anyrig down",
            ));
        };
        let words: Vec<_> = names.iter().map(|name| word(name)).collect();
        let body = format!(
            "{}w={}\nset -- {}\n{LOOK}",
            self.rules(),
            String::from_utf8_lossy(&script::place(work.as_ref())),
            words.join(" ")
        );
        let said = self.access().await?.step(&body).await?;
        let text = String::from_utf8_lossy(&said.out).into_owned();
        let parts: Vec<_> = text.split('\0').collect();
        let (runs, pushes) = (self.open_runs()?, self.pushes_that_stand()?);
        let (mut work, mut folders) = (work, Vec::new());
        for [what, path, why, kib, files, sent] in parts.as_chunks::<6>().0 {
            if matches!(*what, "work" | "none") && path.starts_with('/') {
                work = (*path).to_owned();
            }
            if *what != "folder" {
                continue;
            }
            let name = path.rsplit('/').next().unwrap_or_default();
            if !is_name(name) || !path.starts_with('/') {
                continue;
            }
            let is_in_it = |run: &Record| {
                let Body::Run(run) = &run.body else {
                    return false;
                };
                let folder = run.folder.as_deref().unwrap_or_default();
                // Another way to write the same folder is not found here. The look at the processes finds it.
                folder == *path || folder.starts_with(&format!("{path}/"))
            };
            let stays = if runs.iter().any(is_in_it) {
                Some(Kept::Run)
            } else {
                Kept::of(why)
            };
            let number = |text: &str| text.trim().parse::<u64>().ok();
            let pushed = pushes.iter().find(|(_, copy)| copy.to == *path);
            folders.push(Folder {
                name: name.to_owned(),
                path: (*path).to_owned(),
                stays,
                kib: number(kib),
                pushed_at: pushed.map(|(record, _)| record.created_at),
                has_more: number(files) > number(sent),
            });
        }
        // One that was named and is not there says so too. Its work folder may be missing as a whole.
        for name in names {
            if !folders.iter().any(|folder| folder.name == *name) {
                folders.push(Folder {
                    name: name.clone(),
                    path: format!("{work}/{name}"),
                    stays: Some(Kept::Gone),
                    kib: None,
                    pushed_at: None,
                    has_more: false,
                });
            }
        }
        Ok((work, folders))
    }

    pub(super) fn rules(&self) -> String {
        format!(
            "own_node={}; own_server={}\n{COMMON}{RULES}",
            self.node, self.record.id
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name goes into a path that is deleted.
    #[test]
    fn a_way_elsewhere_is_no_name() {
        for good in ["anyrig", "a b", ".hidden", "it's"] {
            assert!(is_name(good), "{good}");
        }
        let long = "a".repeat(10_000);
        for bad in [
            "", ".", "..", "../x", "a/b", "/etc", "-rf", "a\nb", "a\0", &long,
        ] {
            assert!(!is_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn an_answer_that_makes_no_sense_gives_no_right_to_delete() {
        assert_eq!(Kept::of("may-go"), None);
        for word in ["", "yes", "may-go ", "not-ours"] {
            assert_eq!(Kept::of(word), Some(Kept::NotOurs), "{word:?}");
        }
    }
}
