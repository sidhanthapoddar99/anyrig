//! Which files of this computer a push takes. In a git checkout git says it, and elsewhere it is everything.
//! It never follows a link, and what may hold secrets stays here.

mod git;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, HashSet},
    ffi::{OsStr, OsString},
    fs::{self, Metadata},
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use anyrig_types::cause::{Cause, Refusal};
use schemars::JsonSchema;
use serde::Serialize;

use self::git::{git_ignores, git_lists, is_in_git};
use super::names::{INSIDE, holds_a_secret, is_git, is_secret};

/// What a push would send.
#[derive(Clone, Debug)]
pub struct Picked {
    /// The folder here that it comes from.
    pub root: PathBuf,
    /// What the person called that folder. Nothing when it has no name, such as `/`.
    pub name: Option<OsString>,
    /// By their folder and then by their name.
    pub(crate) entries: Vec<Entry>,
    pub left_out: Vec<LeftOut>,
    /// One file was named and not its folder. Then nothing is removed on the server.
    pub(crate) is_one_file: bool,
}

/// One file, link or folder, by its path inside the folder that is copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Folder,
    File { size: u64 },
    Link { target: OsString },
}

/// Something that was not copied.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
pub struct LeftOut {
    /// Its path inside the folder. What is no text in it is written with a sign in its place.
    pub path: String,
    pub why: Why,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    /// It may hold secrets: a `.env` file, or another name of one.
    Secrets,
    /// A submodule of git that is not checked out here.
    EmptySubmodule,
    /// No file, link or folder, such as a socket.
    NoFile,
    /// anyrig keeps its own list under this name in the folder on the server.
    OwnName,
    /// A link on the server that leads out of the folder.
    LinkOutside,
    /// Git's own folder on the server. Its settings can name a program that runs here as soon as git looks.
    Git,
}

impl Picked {
    /// Looks at what stands at `path` here, and changes nothing.
    pub fn of(path: &Path) -> Result<Self, Refusal> {
        let real = fs::canonicalize(path).map_err(|e| unreadable(path, &e))?;
        let given = path.file_name().or(real.file_name());
        let its = fs::metadata(&real).map_err(|e| unreadable(path, &e))?;
        // A file in a folder of that name belongs to the secrets too.
        let folder = real.parent().filter(|_| !its.is_dir());
        let folder = folder.and_then(Path::file_name);
        let names = [given, real.file_name(), folder];
        if names.into_iter().flatten().any(is_secret) {
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "{} may hold secrets, and anyrig never sends such a file to a server",
                    path.display()
                ),
                "Set what the command needs on the server yourself, with anyrig ssh. A value that is given to anyrig exec \
                 stands in its history",
            ));
        }
        if real.iter().any(is_git) {
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "{} belongs to git itself, which is never sent",
                    path.display()
                ),
                "Name the folder that git keeps",
            ));
        }
        if its.is_dir() {
            let name = given.map(OsStr::to_owned);
            let mut pick = Pick::default();
            pick.folder(&real)?;
            return pick.picked(real, name);
        }
        let (Some(folder), Some(file), true) = (real.parent(), real.file_name(), its.is_file())
        else {
            return Err(Refusal::new(
                Cause::Usage,
                format!("{} is no file and no folder", path.display()),
                "Name a file or a folder",
            ));
        };
        let mut pick = Pick::default();
        pick.found
            .insert(file.into(), Kind::File { size: its.len() });
        let name = folder.file_name().map(OsStr::to_owned);
        let mut picked = pick.picked(folder.to_owned(), name)?;
        picked.is_one_file = true;
        Ok(picked)
    }

    /// How many files and links, and how many bytes the files hold.
    pub fn size(&self) -> (u64, u64) {
        let sizes = self.entries.iter().filter_map(|entry| match entry.kind {
            Kind::Folder => None,
            Kind::File { size } => Some(size),
            Kind::Link { .. } => Some(0),
        });
        sizes.fold((0, 0), |(files, bytes), size| (files + 1, bytes + size))
    }

    /// What was named, by its real path.
    pub fn from(&self) -> PathBuf {
        match self.entries.first() {
            Some(file) if self.is_one_file => self.root.join(&file.path),
            _ => self.root.clone(),
        }
    }

    /// Every file and link by its path, for a person to look at.
    pub fn files(&self) -> Vec<String> {
        let files = self.entries.iter();
        let files = files.filter(|entry| entry.kind != Kind::Folder);
        files.map(|entry| shown(&entry.path)).collect()
    }
}

pub(crate) fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn unreadable(path: &Path, error: &io::Error) -> Refusal {
    Refusal::new(
        Cause::Usage,
        format!("{} cannot be read: {error}", path.display()),
        "Name a file or a folder of this computer that you can read",
    )
}

/// What was found so far.
#[derive(Default)]
struct Pick {
    found: BTreeMap<PathBuf, Kind>,
    left_out: Vec<LeftOut>,
    /// Files with more than one name here, as their disk and their number on it.
    shared: Vec<(PathBuf, (u64, u64))>,
}

impl Pick {
    fn folder(&mut self, root: &Path) -> Result<(), Refusal> {
        if !is_in_git(root) || git_ignores(root)? {
            return self.everything(root, Path::new(""));
        }
        self.by_git(root, Path::new(""))
    }

    /// Everything below a folder, also folders with nothing in them.
    fn everything(&mut self, root: &Path, below: &Path) -> Result<(), Refusal> {
        let here = root.join(below);
        let read = || -> io::Result<Vec<OsString>> {
            let all = fs::read_dir(&here)?.map(|one| Ok(one?.file_name()));
            all.collect()
        };
        for name in read().map_err(|e| unreadable(&here, &e))? {
            if is_git(&name) {
                continue;
            }
            let path = below.join(name);
            let Some(its) = look(root, &path)? else {
                continue;
            };
            if self.add(root, path.clone(), &its)? && its.is_dir() {
                self.everything(root, &path)?;
            }
        }
        Ok(())
    }

    /// What git tracks or would add below a folder. `below` is where that folder stands in the root.
    fn by_git(&mut self, root: &Path, below: &Path) -> Result<(), Refusal> {
        let here = root.join(below);
        let mut real = HashSet::new();
        for name in git_lists(&here)? {
            let path = below.join(name);
            // Git still lists what is behind a folder that has become a link here. It is gone for git too.
            if !stands_in_real_folders(root, &path, &mut real) {
                continue;
            }
            let Some(its) = look(root, &path)? else {
                continue;
            };
            if !its.is_dir() {
                self.add(root, path, &its)?;
            } else if holds_a_secret(&path) {
                self.leave(&path, Why::Secrets);
            } else if fs::symlink_metadata(root.join(&path).join(".git")).is_ok() {
                // Git names another repository inside only as a whole.
                self.found.insert(path.clone(), Kind::Folder);
                self.by_git(root, &path)?;
            } else {
                self.leave(&path, Why::EmptySubmodule);
            }
        }
        Ok(())
    }

    /// Whether it was taken.
    fn add(&mut self, root: &Path, path: PathBuf, its: &Metadata) -> Result<bool, Refusal> {
        if path.iter().next().is_some_and(|name| name == INSIDE) {
            self.leave(&path, Why::OwnName);
            return Ok(false);
        }
        if holds_a_secret(&path) {
            self.leave(&path, Why::Secrets);
            return Ok(false);
        }
        let kind = if its.is_dir() {
            Kind::Folder
        } else if its.is_file() {
            if its.nlink() > 1 {
                self.shared.push((path.clone(), (its.dev(), its.ino())));
            }
            Kind::File { size: its.len() }
        } else if its.is_symlink() {
            let here = root.join(&path);
            let target = fs::read_link(&here).map_err(|e| unreadable(&here, &e))?;
            Kind::Link {
                target: target.into(),
            }
        } else {
            self.leave(&path, Why::NoFile);
            return Ok(false);
        };
        self.found.insert(path, kind);
        Ok(true)
    }

    fn leave(&mut self, path: &Path, why: Why) {
        self.left_out.push(LeftOut {
            path: shown(path),
            why,
        });
    }

    /// Leaves out what is a second name of a file with secrets that stands somewhere beside the files.
    fn leave_second_names(&mut self, root: &Path) {
        if self.shared.is_empty() {
            return;
        }
        let folders: HashSet<_> = self
            .found
            .keys()
            .flat_map(|path| path.ancestors().skip(1))
            .map(|folder| root.join(folder))
            .collect();
        let inside = folders
            .iter()
            .filter_map(|folder| fs::read_dir(folder).ok());
        let secrets: HashSet<_> = inside
            .flatten()
            .flatten()
            .filter(|one| is_secret(&one.file_name()))
            .filter_map(|one| fs::symlink_metadata(one.path()).ok())
            .map(|its| (its.dev(), its.ino()))
            .collect();
        for (path, file) in std::mem::take(&mut self.shared) {
            if secrets.contains(&file) {
                self.found.remove(&path);
                self.leave(&path, Why::Secrets);
            }
        }
    }

    fn picked(mut self, root: PathBuf, name: Option<OsString>) -> Result<Picked, Refusal> {
        self.leave_second_names(&root);
        // Every folder on the way to a file has to be made there too.
        let folders: Vec<PathBuf> = self
            .found
            .keys()
            .flat_map(|path| path.ancestors().skip(1))
            .filter(|folder| !folder.as_os_str().is_empty())
            .map(Path::to_owned)
            .collect();
        for folder in folders {
            self.found.insert(folder, Kind::Folder);
        }
        let mut entries: Vec<_> = self
            .found
            .into_iter()
            .map(|(path, kind)| Entry { path, kind })
            .collect();
        entries.sort_by(|a, b| (a.path.parent(), &a.path).cmp(&(b.path.parent(), &b.path)));
        self.left_out.sort();
        self.left_out.dedup();
        Ok(Picked {
            root,
            name,
            entries,
            left_out: self.left_out,
            is_one_file: false,
        })
    }
}

/// What stands there itself, and nothing when it is gone.
fn look(root: &Path, path: &Path) -> Result<Option<Metadata>, Refusal> {
    let path = root.join(path);
    match fs::symlink_metadata(&path) {
        Ok(its) => Ok(Some(its)),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(unreadable(&path, &e)),
    }
}

/// Whether each folder on the way to it is a folder and no link. `real` remembers those that are.
fn stands_in_real_folders(root: &Path, path: &Path, real: &mut HashSet<PathBuf>) -> bool {
    let on_the_way = path.ancestors().skip(1);
    on_the_way
        .filter(|folder| !folder.as_os_str().is_empty())
        .all(|folder| {
            let is_known = real.contains(folder);
            let is_real =
                is_known || fs::symlink_metadata(root.join(folder)).is_ok_and(|its| its.is_dir());
            if is_real && !is_known {
                real.insert(folder.to_owned());
            }
            is_real
        })
}
