//! Taking in what a server sends. It is hostile until it is checked, so anyrig unpacks it itself: each entry
//! is checked before anything of it is written, and each folder on the way to it is opened as a folder, never
//! through a link.

use std::{
    cell::Cell,
    collections::HashMap,
    ffi::{OsStr, OsString},
    fmt::Display,
    fs::File,
    io::{self, Read, Write},
    os::{fd::OwnedFd, unix::ffi::OsStrExt},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use rustix::fs::{
    AtFlags, Mode, OFlags, Timespec, Timestamps, futimens, linkat, mkdirat, openat, symlinkat,
};
use tar::{Archive, Entry, EntryType, Header};

use super::{
    names::{is_git, is_of_one_server, is_own, link_stays_inside},
    pack::Progress,
    pick::{LeftOut, Why, shown},
};

/// How much is written at once.
const PIECE: usize = 128 * 1024;
/// Longer than any path that a system takes.
const LONGEST_NAME: u64 = 8 * 1024;
/// The most that one entry may say about the next one.
const LONGEST_NOTE: u64 = 1024 * 1024;
/// How many folders may stand in each other. Whoever removes them again holds each of them open.
const DEEPEST: usize = 128;
/// The most that may follow the last entry. `tar` fills its last block with zeros.
const REST: u64 = 1024 * 1024;
/// The rights to run a program as somebody else.
const SET_ID: u32 = 0o6000;

/// The most that is taken.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Most {
    pub(crate) bytes: u64,
    pub(crate) entries: u64,
}

/// Why nothing of it is kept.
#[derive(Debug)]
pub(crate) enum Bad {
    /// It breaks a rule. This says which one, and with what.
    Unsafe(String),
    /// This folder in it is a git repository by itself, without a `.git` around it.
    Repository(String),
    /// It is more than the server had said.
    TooMuch,
    /// It ended before its end.
    Cut,
    /// It arrived, and `tar` on the server says that something went wrong there.
    Failed,
    /// This computer could not write it.
    Here(String),
}

/// What arrived.
#[derive(Debug, Default)]
pub(crate) struct Got {
    /// Links count too, and folders do not.
    pub(crate) files: u64,
    pub(crate) bytes: u64,
    pub(crate) left_out: Vec<LeftOut>,
}

/// What a name in the stream has become here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Made {
    Folder,
    File,
    Link,
    LeftOut,
}

/// One stream, and the folder that takes it in.
pub(crate) struct Unpack<'u> {
    pub(crate) root: OwnedFd,
    /// The name of the one file that was asked for. Without it anything may come.
    pub(crate) only: Option<OsString>,
    /// Whether what belongs to one server alone is left out. The server leaves it out already, where its `tar`
    /// can do that.
    pub(crate) is_save: bool,
    /// What the server says at the end, with the code of its `tar` behind it.
    pub(crate) secret: String,
    pub(crate) most: Most,
    pub(crate) progress: &'u Progress,
    pub(crate) stop: &'u AtomicBool,
}

/// The work on one stream.
struct Work<'u> {
    its: &'u Unpack<'u>,
    made: HashMap<PathBuf, Made>,
    /// The folder that was written to last, because the next file mostly stands in it too.
    last: Option<(PathBuf, OwnedFd)>,
    /// What came before an entry and is meant for it.
    name: Option<Vec<u8>>,
    link: Option<Vec<u8>>,
    /// All bytes that the entries hold, whatever they are.
    taken: u64,
    headers: u64,
    got: Got,
}

/// The stream, which remembers whether it has ended.
struct From<'f, R> {
    from: R,
    has_ended: &'f Cell<bool>,
    stop: &'f AtomicBool,
}

impl<R: Read> Read for From<'_, R> {
    fn read(&mut self, piece: &mut [u8]) -> io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            self.has_ended.set(true);
            return Ok(0);
        }
        let count = self.from.read(piece)?;
        if count == 0 && !piece.is_empty() {
            self.has_ended.set(true);
        }
        Ok(count)
    }
}

impl Unpack<'_> {
    pub(crate) fn run(&self, from: impl Read) -> Result<Got, Bad> {
        let has_ended = Cell::new(false);
        // A stream that ends in the middle of an entry is cut. Everything else that cannot be read was
        // written that way.
        let odd = |e: io::Error| {
            if has_ended.get() {
                Bad::Cut
            } else {
                Bad::Unsafe(format!("an entry cannot be read: {e}"))
            }
        };
        let mut archive = Archive::new(From {
            from,
            has_ended: &has_ended,
            stop: self.stop,
        });
        let mut work = Work {
            its: self,
            made: HashMap::new(),
            last: None,
            name: None,
            link: None,
            taken: 0,
            headers: 0,
            got: Got::default(),
        };
        for entry in archive.entries().map_err(odd)?.raw(true) {
            work.entry(&mut entry.map_err(odd)?)?;
        }
        self.end(archive.into_inner())?;
        if self.only.is_some() && work.got.files != 1 {
            return Err(Bad::Unsafe("the file itself did not come".to_owned()));
        }
        if let Some(folder) = work.repository() {
            return Err(Bad::Repository(shown(folder)));
        }
        work.got.left_out.sort();
        Ok(work.got)
    }

    /// What follows the entries: zeros, and the word that says how `tar` on the server ended.
    fn end(&self, rest: impl Read) -> Result<(), Bad> {
        let mut text = Vec::new();
        let read = rest.take(REST + 1).read_to_end(&mut text);
        read.map_err(|_| Bad::Cut)?;
        if text.len() as u64 > REST {
            return Err(Bad::Unsafe("it goes on behind its end".to_owned()));
        }
        let begin = text.iter().position(|byte| *byte != 0);
        let word = String::from_utf8_lossy(&text[begin.unwrap_or(text.len())..]);
        match word.strip_prefix(&self.secret).map(str::trim) {
            Some("0") => Ok(()),
            Some(_) => Err(Bad::Failed),
            None => Err(Bad::Cut),
        }
    }
}

impl Work<'_> {
    fn entry(&mut self, entry: &mut Entry<'_, impl Read>) -> Result<(), Bad> {
        self.headers += 1;
        self.taken = self.taken.saturating_add(entry.size());
        // A name and a link's target may each come as an entry of their own before the real one.
        let most_headers = self.its.most.entries.saturating_mul(4);
        if self.taken > self.its.most.bytes || self.headers > most_headers {
            return Err(Bad::TooMuch);
        }
        let header = entry.header().clone();
        let kind = header.entry_type();
        match kind {
            EntryType::GNULongName => {
                return note(entry, LONGEST_NAME).map(|its| self.name = Some(name(its)));
            }
            EntryType::GNULongLink => {
                return note(entry, LONGEST_NAME).map(|its| self.link = Some(name(its)));
            }
            EntryType::XHeader | EntryType::XGlobalHeader => {
                let text = note(entry, LONGEST_NOTE)?;
                return self.note_of_pax(&text, kind == EntryType::XGlobalHeader);
            }
            _ => {}
        }
        let given = self.name.take();
        let given = given.unwrap_or_else(|| header.path_bytes().into_owned());
        let link = self.link.take();
        let link = link.or_else(|| header.link_name_bytes().map(std::borrow::Cow::into_owned));
        let path = inside(&given)?;
        let called = || shown(Path::new(OsStr::from_bytes(&given)));
        if let Some(only) = &self.its.only
            && (path.as_os_str() != only || !kind.is_file())
        {
            return Err(Bad::Unsafe(format!("{} was not asked for", called())));
        }
        if matches!(kind, EntryType::Char | EntryType::Block) {
            return Err(Bad::Unsafe(format!("{} is a device", called())));
        }
        if path.as_os_str().is_empty() {
            return match kind {
                EntryType::Directory => Ok(()),
                _ => Err(Bad::Unsafe("a file has no name".to_owned())),
            };
        }
        if self.its.is_save && is_of_one_server(&path) {
            return Ok(());
        }
        if path.iter().any(is_own) {
            if path.file_name().is_some_and(is_own) {
                self.leave(path, Why::OwnName);
            }
            return Ok(());
        }
        if path.iter().any(is_git) {
            if path.file_name().is_some_and(is_git) {
                self.leave(path, Why::Git);
            }
            return Ok(());
        }
        match (self.made.get(&path), kind) {
            (None, _) | (Some(Made::Folder), EntryType::Directory) => {}
            _ => return Err(Bad::Unsafe(format!("{} comes twice", called()))),
        }
        match kind {
            EntryType::Directory => self.folder(&path).map(drop),
            EntryType::Regular | EntryType::Continuous if !given.ends_with(b"/") => {
                self.file(entry, &header, path)
            }
            EntryType::Symlink => self.link(path, &link.unwrap_or_default()),
            EntryType::Link => self.second_name(path, &link.unwrap_or_default()),
            EntryType::Fifo => {
                self.folder(path.parent().unwrap_or(Path::new("")))?;
                self.leave(path, Why::NoFile);
                Ok(())
            }
            _ => Err(Bad::Unsafe(format!(
                "{} is of a kind that no file has",
                called()
            ))),
        }
    }

    /// A folder that git takes for a repository, by the names that git itself looks for. Whoever runs git in
    /// it, or has a prompt that does, runs what its settings name.
    fn repository(&self) -> Option<&Path> {
        const NAMES: [&str; 4] = ["head", "commondir", "objects", "refs"];
        let mut seen: HashMap<&Path, [bool; NAMES.len()]> = HashMap::new();
        for (path, _) in self.made.iter().filter(|(_, made)| **made != Made::LeftOut) {
            let name = path.file_name().unwrap_or_default();
            let Some(at) = NAMES.iter().position(|one| name.eq_ignore_ascii_case(one)) else {
                continue;
            };
            let folder = path.parent().unwrap_or(Path::new(""));
            let its = seen.entry(folder).or_default();
            its[at] = true;
            let [head, elsewhere, objects, refs] = *its;
            if head && (elsewhere || (objects && refs)) {
                return Some(folder);
            }
        }
        None
    }

    /// What `tar` notes in its newer form. Only a name is taken from it: a size would say something else
    /// than the entry itself, and one of the two would be a lie.
    fn note_of_pax(&mut self, text: &[u8], is_for_all: bool) -> Result<(), Bad> {
        for (key, value) in
            pax(text).ok_or_else(|| Bad::Unsafe("a note cannot be read".to_owned()))?
        {
            let is_name = matches!(key, b"path" | b"linkpath");
            if key == b"size" || key.starts_with(b"GNU.sparse.") || (is_name && is_for_all) {
                return Err(Bad::Unsafe(format!(
                    "a note gives another {}",
                    String::from_utf8_lossy(key)
                )));
            }
            match key {
                b"path" => self.name = Some(value.to_vec()),
                b"linkpath" => self.link = Some(value.to_vec()),
                _ => {}
            }
        }
        Ok(())
    }

    fn file(
        &mut self,
        entry: &mut Entry<'_, impl Read>,
        header: &Header,
        path: PathBuf,
    ) -> Result<(), Bad> {
        let odd = |e: io::Error| Bad::Unsafe(format!("{} cannot be read: {e}", shown(&path)));
        let mode = header.mode().map_err(odd)?;
        if mode & SET_ID != 0 {
            return Err(Bad::Unsafe(format!(
                "{} would run as somebody else",
                shown(&path)
            )));
        }
        let (folder, name) = self.place_of(&path)?;
        let flags =
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        // The system takes away what this person's own settings never give.
        let file = openat(
            &folder,
            name,
            flags,
            Mode::from_raw_mode((mode & 0o777) as _),
        )
        .map_err(|e| cannot(&path, e))?;
        let mut file = File::from(file);
        let (mut piece, mut left) = (vec![0; PIECE], entry.size());
        while left > 0 {
            let count = entry.read(&mut piece).map_err(|_| Bad::Cut)?;
            if count == 0 {
                return Err(Bad::Cut);
            }
            file.write_all(&piece[..count])
                .map_err(|e| cannot(&path, e))?;
            self.its.progress.add(count);
            left = left.saturating_sub(count as u64);
        }
        let time = i64::try_from(header.mtime().map_err(odd)?).unwrap_or(0);
        let time = Timespec {
            tv_sec: time,
            tv_nsec: 0,
        };
        let both = Timestamps {
            last_access: time,
            last_modification: time,
        };
        futimens(&file, &both).map_err(|e| cannot(&path, e))?;
        self.got.bytes += entry.size();
        self.made(path, Made::File)
    }

    fn link(&mut self, path: PathBuf, target: &[u8]) -> Result<(), Bad> {
        let (folder, name) = self.place_of(&path)?;
        let depth = path.iter().count() - 1;
        let target = OsStr::from_bytes(target);
        if !link_stays_inside(Path::new(target), depth) {
            self.leave(path, Why::LinkOutside);
            return Ok(());
        }
        symlinkat(target, &folder, name).map_err(|e| cannot(&path, e))?;
        self.made(path, Made::Link)
    }

    /// One more name for a file that came before.
    fn second_name(&mut self, path: PathBuf, target: &[u8]) -> Result<(), Bad> {
        let of = inside(target)?;
        if self.made.get(&of) != Some(&Made::File) {
            return Err(Bad::Unsafe(format!(
                "{} is a second name of something that did not come",
                shown(&path)
            )));
        }
        let (its, its_name) = self.place_of(&of)?;
        let (folder, name) = self.place_of(&path)?;
        linkat(&its, its_name, &folder, name, AtFlags::empty()).map_err(|e| cannot(&path, e))?;
        self.made(path, Made::File)
    }

    /// The folder that it stands in, and its name there.
    fn place_of<'p>(&mut self, path: &'p Path) -> Result<(OwnedFd, &'p OsStr), Bad> {
        let folder = self.folder(path.parent().unwrap_or(Path::new("")))?;
        Ok((folder, path.file_name().unwrap_or_default()))
    }

    /// Opens a folder, and makes what is missing of it. Each name on the way has to be a folder that this
    /// stream has made.
    fn folder(&mut self, path: &Path) -> Result<OwnedFd, Bad> {
        let again = |folder: &OwnedFd| folder.try_clone().map_err(|e| cannot(path, e));
        if let Some((last, folder)) = &self.last
            && last == path
        {
            return again(folder);
        }
        let mut folder = again(&self.its.root)?;
        let mut here = PathBuf::new();
        for name in path {
            here.push(name);
            match self.made.get(&here) {
                Some(Made::Folder) => {}
                Some(_) => {
                    return Err(Bad::Unsafe(format!(
                        "something in {}, which is no folder",
                        shown(&here)
                    )));
                }
                None => {
                    mkdirat(&folder, name, Mode::from_raw_mode(0o777))
                        .map_err(|e| cannot(&here, e))?;
                    self.made(here.clone(), Made::Folder)?;
                }
            }
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            folder = openat(&folder, name, flags, Mode::empty()).map_err(|e| cannot(&here, e))?;
        }
        self.last = Some((path.to_owned(), again(&folder)?));
        Ok(folder)
    }

    fn made(&mut self, path: PathBuf, what: Made) -> Result<(), Bad> {
        if matches!(what, Made::File | Made::Link) {
            self.got.files += 1;
            self.its.progress.add_file();
        }
        self.made.insert(path, what);
        if self.made.len() as u64 > self.its.most.entries {
            return Err(Bad::TooMuch);
        }
        Ok(())
    }

    fn leave(&mut self, path: PathBuf, why: Why) {
        self.got.left_out.push(LeftOut {
            path: shown(&path),
            why,
        });
        self.made.insert(path, Made::LeftOut);
    }
}

/// The refusal for something that this computer did not take. Two names that differ on the server may be
/// one here, where the system does not tell capitals from small letters.
fn cannot(path: &Path, error: impl Into<io::Error> + Display) -> Bad {
    let error = error.into();
    if error.kind() == io::ErrorKind::AlreadyExists {
        return Bad::Unsafe(format!(
            "{} has the name of something that came before it",
            shown(path)
        ));
    }
    Bad::Here(format!("{}: {error}", shown(path)))
}

/// The path of an entry inside the folder. It is empty for the folder itself.
fn inside(name: &[u8]) -> Result<PathBuf, Bad> {
    let given = Path::new(OsStr::from_bytes(name));
    let mut path = PathBuf::new();
    for part in given.components() {
        match part {
            Component::CurDir => {}
            Component::Normal(name) => path.push(name),
            _ => {
                return Err(Bad::Unsafe(format!("{} leaves the folder", shown(given))));
            }
        }
    }
    if name.is_empty() || name.contains(&0) || path.iter().count() > DEEPEST {
        return Err(Bad::Unsafe(format!("{} is no name", shown(given))));
    }
    Ok(path)
}

/// The content of an entry that says something about the next one.
fn note(entry: &mut Entry<'_, impl Read>, most: u64) -> Result<Vec<u8>, Bad> {
    let size = entry.size();
    if size > most {
        return Err(Bad::Unsafe("a name is longer than any name".to_owned()));
    }
    let mut text = Vec::new();
    entry.read_to_end(&mut text).map_err(|_| Bad::Cut)?;
    if text.len() as u64 != size {
        return Err(Bad::Cut);
    }
    Ok(text)
}

/// A name without the zero that ends it.
fn name(mut text: Vec<u8>) -> Vec<u8> {
    if text.last() == Some(&0) {
        text.pop();
    }
    text
}

/// The keys and values of a note. Each line has its own length in front.
fn pax(mut text: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
    let mut all = Vec::new();
    while !text.is_empty() {
        let space = text.iter().position(|byte| *byte == b' ')?;
        let length: usize = std::str::from_utf8(&text[..space]).ok()?.parse().ok()?;
        let line = text.get(space + 1..length)?.strip_suffix(b"\n")?;
        let equals = line.iter().position(|byte| *byte == b'=')?;
        all.push((&line[..equals], &line[equals + 1..]));
        text = &text[length..];
    }
    Some(all)
}
