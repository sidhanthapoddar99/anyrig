//! The scripts of one push: the check before anything is changed, and the step that moves the files.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fmt::Write as _,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use anyrig_types::id::RecordId;

use super::{
    super::pick::{Entry, Kind},
    COMMON, Its, Last, MARK, State, There,
    calls::Calls,
    shell::{CHECK, DONE, RUN},
};
use crate::script::{quoted, word};

/// One push, for the scripts that go along with its files.
pub(crate) struct Placing<'p> {
    pub(crate) id: &'p RecordId,
    pub(crate) there: &'p There,
    pub(crate) from: &'p Path,
    pub(crate) entries: &'p [Entry],
    /// Remove nothing: only one file goes, or the person said to write over what is there.
    pub(crate) keeps_the_rest: bool,
    /// Write also over what no push has put there.
    pub(crate) overwrites: bool,
    /// Who made the folder, for a later clean on an own server. A rented one goes with all its folders.
    pub(crate) owner: Option<String>,
}

/// The files of anyrig's own that go behind the others in the stream.
pub(crate) struct Own {
    pub(crate) last: Vec<u8>,
    pub(crate) check: Vec<u8>,
    pub(crate) run: Vec<u8>,
    /// How many files and links of the last push are removed.
    pub(crate) removed: u64,
}

/// The path as the scripts write it, from inside the folder.
fn here(path: &Path) -> Vec<u8> {
    [b"./", path.as_os_str().as_bytes()].concat()
}

/// The folder that it stands in, with a slash behind it.
fn folder_of(path: &Path) -> Vec<u8> {
    let parent = path.parent().unwrap_or(Path::new(""));
    let mut folder = here(parent);
    if !parent.as_os_str().is_empty() {
        folder.push(b'/');
    }
    folder
}

/// A condition that every folder on the way to it is a real one, and no link that leads elsewhere.
fn if_real(path: &Path) -> Vec<u8> {
    let mut on_the_way: Vec<_> = path
        .ancestors()
        .skip(1)
        .filter(|folder| !folder.as_os_str().is_empty())
        .collect();
    if on_the_way.is_empty() {
        return Vec::new();
    }
    on_the_way.reverse();
    let mut text = b"real".to_vec();
    for folder in on_the_way {
        text.push(b' ');
        text.extend(quoted(&here(folder)));
    }
    text.extend(b" && ");
    text
}

/// What the scripts that go along with the files begin with.
fn names_of(id: &RecordId, there: &There, stands_in: &str) -> String {
    let mut text = String::new();
    let _ = write!(
        text,
        "LC_ALL=C; export LC_ALL\nt={}\nm={}\nid={id}\nn=\"$m/{stands_in}\"\ns=\"$n/files\"\n",
        word(&there.folder),
        word(&there.beside),
    );
    text
}

impl Placing<'_> {
    /// Writes down who made the folder.
    fn owned(&self) -> String {
        self.owner.as_ref().map_or_else(String::new, |owner| {
            format!(
                "printf %s {} >\"$m/owner\" || fail 'the list of the copy could not be written'\n",
                word(owner)
            )
        })
    }

    pub(crate) fn own(&self) -> Own {
        let new: BTreeMap<&Path, Its> = self
            .entries
            .iter()
            .map(|entry| (entry.path.as_path(), Its::of(&entry.kind)))
            .collect();
        let is_ours = self.there.state == State::Ours;
        let none = BTreeMap::new();
        let old = if is_ours {
            &self.there.last.entries
        } else {
            &none
        };
        let (mut last, mut gone) = (BTreeMap::new(), Vec::new());
        for (path, its) in old {
            let now = new.get(path.as_path());
            if now.is_some_and(|now| *its != Its::Folder || *now == Its::Folder) {
                continue;
            }
            if self.keeps_the_rest {
                last.insert(path.clone(), *its);
            } else {
                gone.push((path.as_path(), *its));
            }
        }
        last.extend(new.iter().map(|(path, its)| (path.to_path_buf(), *its)));
        let last = Last {
            from: self.from.as_os_str().as_bytes().to_vec(),
            entries: last,
        };
        let is_new = self.there.state == State::New;
        let files = gone.iter().filter(|(_, its)| *its != Its::Folder);
        Own {
            last: last.text(self.id),
            check: if is_new { Vec::new() } else { self.check(old) },
            removed: files.count() as u64,
            run: if is_new {
                self.first()
            } else {
                self.next(&gone)
            },
        }
    }

    /// Finds what is in the way before anything is changed, and takes out of the stream what is there already.
    fn check(&self, old: &BTreeMap<PathBuf, Its>) -> Vec<u8> {
        let new_folder = format!("new-{}", self.id);
        let mut text = names_of(self.id, self.there, &new_folder);
        let over = if self.overwrites { "1" } else { "" };
        let _ = write!(
            text,
            "over={over}\nbent=\n{CHECK}\ncd -- \"$t\" || exit 1\n"
        );
        let (mut folders, mut all, mut same) = (Calls::new(), Calls::new(), Calls::new());
        for (at, entry) in self.entries.iter().enumerate() {
            let name = here(&entry.path);
            let before = old.get(&entry.path);
            let call: &[u8] = match (&entry.kind, before) {
                (Kind::Folder, before) => {
                    let is_new = before.is_none_or(|before| *before == Its::Folder);
                    folders.add(if is_new { b"d" } else { b"was" }, Some(at), &name);
                    continue;
                }
                (_, None) => b"x",
                (_, Some(Its::File | Its::Link)) => b"o",
                (_, Some(Its::Folder)) if self.keeps_the_rest => b"x",
                (_, Some(Its::Folder)) => {
                    all.end();
                    all.text.extend(self.replaces(at, &entry.path, old));
                    continue;
                }
            };
            all.add(call, Some(at), &name);
        }
        let files = self.entries.iter();
        for entry in files.filter(|entry| matches!(entry.kind, Kind::File { .. })) {
            same.add(b"b", None, &here(&entry.path));
        }
        let mut text = text.into_bytes();
        // The folders first, because the others go by what is found there.
        for calls in [folders, all, same] {
            text.extend(calls.done());
        }
        text
    }

    /// A folder that becomes a file. It may hold only what the last push put there and what goes now.
    fn replaces(&self, at: usize, path: &Path, old: &BTreeMap<PathBuf, Its>) -> Vec<u8> {
        let mut text = format!("own {at} ").into_bytes();
        text.extend(quoted(&here(path)));
        for one in old
            .keys()
            .filter(|one| one.starts_with(path) && *one != path)
        {
            text.push(b' ');
            text.extend(quoted(&here(one)));
        }
        text.push(b'\n');
        text
    }

    /// The whole folder at once, because nothing is there yet. It keeps the times that its files have here.
    fn first(&self) -> Vec<u8> {
        let mut text = names_of(self.id, self.there, "placing");
        text.push_str(COMMON);
        text.push_str(RUN);
        text.push_str(
            "if [ -d \"$s\" ]; then\n  \
             if [ -L \"$t\" ] || [ -e \"$t\" ]; then fail \"something else stands at $t by now\"; fi\n  \
             mv -- \"$s\" \"$t\" || fail 'the folder could not be moved into its place'\nfi\n",
        );
        text.push_str(&self.owned());
        text.push_str(DONE);
        text.into_bytes()
    }

    /// File by file. One that is new or changed gets the time of its arrival, so that a build there sees it.
    fn next(&self, gone: &[(&Path, Its)]) -> Vec<u8> {
        let mut text = names_of(self.id, self.there, "placing");
        let times = if self.there.state == State::Empty {
            ""
        } else {
            "1"
        };
        let _ = write!(text, "new_times={times}\n{COMMON}{RUN}");
        text.push_str("cd -- \"$t\" || fail 'the folder cannot be opened'\n");
        let mut text = text.into_bytes();

        let mut calls = Calls::new();
        for (path, _) in gone.iter().filter(|(_, its)| *its != Its::Folder) {
            calls.add(&[&if_real(path), &b"g"[..]].concat(), None, &here(path));
        }
        text.extend(calls.done());
        // The deepest first, because a folder goes only when nothing is left in it.
        let folders = gone.iter().filter(|(_, its)| *its == Its::Folder);
        let mut folders: Vec<_> = folders
            .map(|(path, _)| (std::cmp::Reverse(path.iter().count()), *path))
            .collect();
        folders.sort();
        let mut calls = Calls::new();
        for (_, path) in folders {
            calls.add(&[&if_real(path), &b"e"[..]].concat(), None, &here(path));
        }
        text.extend(calls.done());

        let folders: BTreeSet<&Path> = self
            .entries
            .iter()
            .filter(|entry| entry.kind == Kind::Folder)
            .map(|entry| entry.path.as_path())
            .collect();
        let mut calls = Calls::new();
        for path in folders {
            calls.add(b"d", None, &here(path));
        }
        text.extend(calls.done());

        for (call, its) in [("v", Its::File), ("l", Its::Link)] {
            let mut calls = Calls::new();
            for entry in self.entries.iter().filter(|one| Its::of(&one.kind) == its) {
                let to = quoted(&folder_of(&entry.path));
                let begin = [call.as_bytes(), b" ", &to].concat();
                let name = entry.path.file_name().map_or(&b""[..], OsStr::as_bytes);
                calls.add(&begin, None, name);
            }
            text.extend(calls.done());
        }
        text.extend(self.owned().bytes());
        text.extend(DONE.bytes());
        text
    }

    /// Takes in the stream, and moves the files once all of it is there. It says in one word how that went.
    pub(crate) fn receive(&self, secret: &str) -> String {
        let is_new = self.there.state == State::New;
        let new_folder = format!("new-{}", self.id);
        let check = if is_new {
            "if [ -L \"$t\" ] || [ -e \"$t\" ]; then out changed; fi"
        } else {
            "sh ./check >why || out failed\n\
             if [ -s why ]; then say=$(cat why); out \"in-the-way\n$say\"; fi"
        };
        let parent = if is_new {
            "mkdir -p -- \"${t%/*}/\" || { echo closed; exit; }\n"
        } else {
            ""
        };
        format!(
            r#"{MARK}{names}{COMMON}
out() {{ cd /; rm -rf -- "$n"; rmdir -- "$m" 2>/dev/null; echo "$1"; exit 0; }}
trap '' HUP INT TERM PIPE
{parent}[ -d "$m" ] || mkdir -m 700 -- "$m" || {{ echo closed; exit; }}
as_seen() {{ [ "$(its)" = {seen} ] && [ ! -e "$m/placing" ]; }}
as_seen || out changed
for o in "$m"/new-*; do [ ! -d "$o" ] || mv -- "$o" "$m/old-${{o##*/}}"; done
rm -rf -- "$m"/old-*
mkdir -- "$n" && cd -- "$n" || out closed
EXTRACT_UNSAFE_SYMLINKS=1; export EXTRACT_UNSAFE_SYMLINKS
COPYFILE_DISABLE=1; export COPYFILE_DISABLE
tar -xof - 2>err; c=$?
w=; [ ! -f whole ] || read -r w <whole
if [ $c -ne 0 ] || [ "$w" != {secret} ]; then cat err >&2; out cut; fi
{check}
as_seen || out changed
take_over "$n"
mv -- "$n" "$m/placing" || out failed
. "$m/placing/run""#,
            names = names_of(self.id, self.there, &new_folder),
            seen = word(&self.there.id),
        )
    }
}
