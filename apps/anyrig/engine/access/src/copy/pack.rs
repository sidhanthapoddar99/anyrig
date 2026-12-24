//! Writing the files as one stream that every `tar` understands.

use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

use tar::{EntryType, Header};

use super::pick::{Entry, Kind, shown};

/// Every entry begins at a multiple of this.
const BLOCK: usize = 512;
/// How much is read at once.
const PIECE: usize = 128 * 1024;
/// The name under which `tar` carries a name that is too long for its place. The next entry gets it.
const LONG_NAME: &[u8] = b"././@LongLink";
/// The permissions that are kept. The rest could give away the rights of whoever unpacks it.
const RIGHTS: u32 = 0o777;
const FOLDER: u32 = 0o755;

/// How far a copy is. Another thread reads it meanwhile.
#[derive(Debug, Default)]
pub struct Progress {
    files: AtomicU64,
    bytes: AtomicU64,
    /// How many bytes there are in all, as far as somebody has said it.
    all: AtomicU64,
}

impl Progress {
    pub(crate) fn add(&self, bytes: usize) {
        self.bytes.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    pub(crate) fn add_file(&self) {
        self.files.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn expect(&self, bytes: u64) {
        self.all.store(bytes, Ordering::Relaxed);
    }

    /// The files and bytes so far, and the bytes in all.
    pub fn now(&self) -> (u64, u64, u64) {
        let now = |one: &AtomicU64| one.load(Ordering::Relaxed);
        (now(&self.files), now(&self.bytes), now(&self.all))
    }
}

/// Why the stream was not written to its end.
#[derive(Debug)]
pub(crate) enum Broken {
    /// Something is wrong with a file here. This says what.
    Here(String),
    /// Nobody takes the stream any more.
    There,
    /// It was asked to stop.
    Stopped,
}

/// One stream. Each entry is written by hand, because a name has to arrive byte for byte.
pub(crate) struct Stream<'s, W: Write> {
    to: W,
    progress: &'s Progress,
    stop: &'s AtomicBool,
}

impl<'s, W: Write> Stream<'s, W> {
    pub(crate) fn new(to: W, progress: &'s Progress, stop: &'s AtomicBool) -> Self {
        Self { to, progress, stop }
    }

    /// One entry of the folder `root`, under `name` in the stream.
    pub(crate) fn entry(&mut self, root: &Path, name: &OsStr, entry: &Entry) -> Result<(), Broken> {
        let path = root.join(&entry.path);
        match &entry.kind {
            Kind::Folder => return self.folder(name),
            Kind::Link { target } => {
                self.header(name, EntryType::Symlink, 0, (RIGHTS, 0), target.as_bytes())?;
            }
            Kind::File { size } => {
                let changed = |what: &str| Broken::Here(format!("{} {what}", shown(&entry.path)));
                let read = File::options();
                let (file, its) =
                    open(read, &path).map_err(|e| changed(&format!("could not be read: {e}")))?;
                if !its.is_file() || its.len() != *size {
                    return Err(changed("changed while the copy was under way"));
                }
                let about = (its.mode() & RIGHTS, its.mtime().max(0).unsigned_abs());
                self.header(name, EntryType::Regular, *size, about, b"")?;
                self.content(&file, *size)
                    .map_err(|why| why.unwrap_or_else(|| changed("changed while it was read")))?;
                let now = file.metadata().map_err(|e| changed(&e.to_string()))?;
                let when = |its: &std::fs::Metadata| (its.len(), its.mtime(), its.mtime_nsec());
                if when(&now) != when(&its) {
                    return Err(changed("changed while it was read"));
                }
            }
        }
        self.progress.add_file();
        Ok(())
    }

    pub(crate) fn folder(&mut self, name: &OsStr) -> Result<(), Broken> {
        self.header(name, EntryType::Directory, 0, (FOLDER, 0), b"")
    }

    /// A file of anyrig's own.
    pub(crate) fn own(&mut self, name: &str, text: &[u8]) -> Result<(), Broken> {
        let size = text.len() as u64;
        self.header(name.as_ref(), EntryType::Regular, size, (0o600, 0), b"")?;
        self.write(text)?;
        self.fill(size)
    }

    /// The end that every `tar` waits for.
    pub(crate) fn end(mut self) -> Result<(), Broken> {
        self.write(&[0; 2 * BLOCK])?;
        self.to.flush().map_err(|_| Broken::There)
    }

    fn header(
        &mut self,
        name: &OsStr,
        kind: EntryType,
        size: u64,
        (mode, time): (u32, u64),
        link: &[u8],
    ) -> Result<(), Broken> {
        let name = name.as_bytes();
        let mut header = Header::new_gnu();
        let places = header.as_old_mut();
        let (name_fits, link_fits) = (put(&mut places.name, name), put(&mut places.linkname, link));
        if !link_fits {
            self.long(EntryType::GNULongLink, link)?;
        }
        if !name_fits {
            self.long(EntryType::GNULongName, name)?;
        }
        header.set_mode(mode);
        header.set_mtime(time);
        self.finish(header, kind, size)
    }

    /// The whole of a name that does not fit.
    fn long(&mut self, kind: EntryType, name: &[u8]) -> Result<(), Broken> {
        let mut header = Header::new_gnu();
        put(&mut header.as_old_mut().name, LONG_NAME);
        header.set_mode(0o644);
        header.set_mtime(0);
        let size = name.len() as u64 + 1;
        self.finish(header, kind, size)?;
        self.write(name)?;
        self.write(&[0])?;
        self.fill(size)
    }

    fn finish(&mut self, mut header: Header, kind: EntryType, size: u64) -> Result<(), Broken> {
        header.set_uid(0);
        header.set_gid(0);
        header.set_entry_type(kind);
        header.set_size(size);
        header.set_cksum();
        self.write(header.as_bytes())
    }

    /// Exactly so many bytes of the file. Nothing as the error says that it has become shorter.
    fn content(&mut self, mut file: &File, size: u64) -> Result<(), Option<Broken>> {
        let mut piece = vec![0; PIECE];
        let mut left = size;
        while left > 0 {
            let most = usize::try_from(left).map_or(PIECE, |left| left.min(PIECE));
            let count = match file.read(&mut piece[..most]) {
                Ok(0) => return Err(None),
                Ok(count) => count,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(Some(Broken::Here(e.to_string()))),
            };
            self.write(&piece[..count]).map_err(Some)?;
            self.progress.add(count);
            left -= count as u64;
        }
        self.fill(size).map_err(Some)
    }

    /// What is missing to the next block.
    fn fill(&mut self, size: u64) -> Result<(), Broken> {
        let over = (size % BLOCK as u64) as usize;
        if over > 0 {
            self.write(&[0; BLOCK][over..])?;
        }
        Ok(())
    }

    fn write(&mut self, text: &[u8]) -> Result<(), Broken> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(Broken::Stopped);
        }
        self.to.write_all(text).map_err(|_| Broken::There)
    }
}

/// Opens the file itself. A link or a pipe that has taken its place since is not followed and not waited for.
fn open(options: OpenOptions, path: &Path) -> io::Result<(File, std::fs::Metadata)> {
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let flags = i32::try_from(flags.bits()).map_err(io::Error::other)?;
    let mut options = options;
    let file = options.read(true).custom_flags(flags).open(path)?;
    let its = file.metadata()?;
    Ok((file, its))
}

/// Puts a name into its place, as much of it as fits. False says that it was cut.
fn put(place: &mut [u8], name: &[u8]) -> bool {
    let most = name.len().min(place.len());
    place[..most].copy_from_slice(&name[..most]);
    name.len() <= place.len()
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    /// What `tar` lists for one header of a file of this size, without the file itself.
    fn listed(tar: &[&str], size: u64) -> String {
        let (progress, stop) = (Progress::default(), AtomicBool::new(false));
        let mut bytes = Vec::new();
        let mut stream = Stream::new(&mut bytes, &progress, &stop);
        let name = "x".repeat(120);
        stream
            .header(
                name.as_ref(),
                EntryType::Regular,
                size,
                (0o640, 86_400),
                b"",
            )
            .expect("written");
        let mut child = Command::new(tar[0])
            .args(&tar[1..])
            .args(["-tvf", "-"])
            .env("LC_ALL", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("it starts");
        let mut to = child.stdin.take().expect("piped");
        to.write_all(&bytes).expect("sent");
        drop(to);
        let output = child.wait_with_output().expect("it ended");
        String::from_utf8(output.stdout).expect("text")
    }

    /// A size over 8 GiB has no place in the oldest form of `tar`.
    #[test]
    fn a_size_of_any_length_is_understood() {
        let mut tried = 0;
        for tar in [&["tar"][..], &["bsdtar"], &["busybox", "tar"]] {
            if Command::new(tar[0]).arg("--help").output().is_err() {
                continue;
            }
            tried += 1;
            for size in [0, 8_589_934_591, 8_589_934_592, 1_099_511_627_776] {
                let said = listed(tar, size);
                assert!(
                    said.contains(&format!(" {size} ")) && said.contains(&"x".repeat(120)),
                    "{tar:?}: {said}"
                );
            }
        }
        assert!(tried > 0);
    }
}
