//! Bringing files from a server. They appear here under their name only when all of them have arrived.

mod offer;
mod why;

use std::{
    env,
    ffi::OsStr,
    fs::{self, DirBuilder},
    io::{self, BufReader},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use anyrig_base::{files::FOLDER_MODE, random, steps, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{CopyOutcome, Direction, Record},
    words::{bytes, clean},
};
use rustix::fs::{Mode, OFlags, open, statvfs};
use tokio::{task::spawn_blocking, time::timeout};

use self::{
    offer::{Offered, look, name_of, offered, send},
    why::{in_the_way, refused, stopped, usage},
};
use super::{
    folder::{from_the_last, no_folder},
    names::is_git,
    pack::Progress,
    pick::LeftOut,
    place::NoFolder,
    records::Size,
    unpack::{Got, Most, Unpack},
};
use crate::{Host, session::Sink, step::Kept};

/// Where the files stand until all of them are here.
const FILES: &str = "files";
/// How much is read at once.
const PIECE: usize = 256 * 1024;
/// More than the server had said may come, because its files may grow meanwhile: a tenth, and this much.
const MORE_BYTES: u64 = 64 * 1024 * 1024;
const MORE_ENTRIES: u64 = 1000;
/// More names than this do not fit into the memory of every computer.
const MOST_ENTRIES: u64 = 5_000_000;

/// What to bring, and where to.
#[derive(Clone, Copy, Debug)]
pub struct Fetch<'f> {
    /// The folder or the file on the server. Without `/` or `~` in front it is in the folder of the last
    /// push.
    pub from: &'f OsStr,
    /// The new folder or file here. Without one it gets the name that it has on the server.
    pub to: Option<&'f Path>,
    /// Whether it is the saved work of a job, which goes to another server later. What belongs to this one alone
    /// then stays there.
    pub is_save: bool,
}

/// A pull that is whole.
#[derive(Clone, Debug)]
pub struct Pulled {
    pub record: Record,
    /// The real path on the server.
    pub from: String,
    /// The real path here.
    pub to: PathBuf,
    pub files: u64,
    pub bytes: u64,
    pub left_out: Vec<LeftOut>,
}

/// Goes with everything in it when the copy is over, whole or not.
struct Beside(PathBuf);

impl Drop for Beside {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The folder in which a pull collects its files. It stands beside the target, so that they take their place
/// in one step.
pub(crate) fn beside(to: &Path, id: &RecordId) -> PathBuf {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    to.with_file_name(format!(".{name}.anyrig-{id}"))
}

impl Host<'_> {
    /// Copies the files. When it is asked to stop, it breaks off, and nothing of the copy stays.
    pub async fn pull(
        &self,
        fetch: Fetch<'_>,
        progress: &Arc<Progress>,
        asked: &Asked,
    ) -> Result<Pulled, Refusal> {
        self.end()?;
        self.settle_copies()?;
        let last = self.last_folder()?;
        let from = from_the_last(fetch.from, last.as_deref());
        let from = from
            .to_str()
            .filter(|from| !from.chars().any(char::is_control));
        let from = from.ok_or_else(no_plain_text)?;
        let to = target(from, fetch.to)?;
        let offered = tokio::select! {
            offered = self.offered(from, last.as_deref()) => offered?,
            () = asked.reaches(1) => return Err(stopped()),
        };
        if !offered.is_folder && to.exists() {
            return Err(in_the_way(&to));
        }
        let most = most(&offered, &to)?;
        progress.expect(offered.bytes);
        self.fetch(&offered, (to, fetch.is_save), most, progress, asked)
            .await
    }

    /// Looks at what is there, once no push is moving files.
    async fn offered(&self, from: &str, last: Option<&str>) -> Result<Offered, Refusal> {
        let access = self.access().await?;
        loop {
            let said = access.step(&look(from, last)).await?;
            match offered(&said.out) {
                Ok(offered) => return Ok(offered),
                Err(NoFolder::Moving { folder, beside }) => {
                    access.settle_moving(&folder, &beside, None).await?;
                }
                Err(NoFolder::Strange) => return Err(no_folder(from, &NoFolder::Strange)),
                Err(_) => {
                    return Err(Refusal::new(
                        Cause::NoFolder,
                        format!(
                            "{} is not on the server, or it cannot be opened, or it is no file and no folder",
                            clean(from)
                        ),
                        "Without / or ~ in front the path begins in the folder of the last push, and in the \
                         home when nothing was pushed",
                    ));
                }
            }
        }
    }

    async fn fetch(
        &self,
        offered: &Offered,
        (to, is_save): (PathBuf, bool),
        most: Most,
        progress: &Arc<Progress>,
        asked: &Asked,
    ) -> Result<Pulled, Refusal> {
        let Some(text) = to.to_str() else {
            return Err(usage(format!("{} is no plain text", to.display())));
        };
        let record = self.plan_copy(Direction::Pull, offered.path.clone(), text.to_owned())?;
        let secret = random::bytes::<16>()?.map(|byte| format!("{byte:02x}"));
        let secret = secret.concat();
        let access = self.access().await?;
        let send = send(offered, &secret, is_save);
        let mut session = tokio::select! {
            session = access.begin_step(&send) => session?,
            () = asked.reaches(1) => return Err(stopped()),
        };
        // The record first: whoever finds it open after a crash removes the folder.
        let begun = self.begin_copy(record)?;
        steps::reached("pull.recorded");
        let stop = Arc::new(AtomicBool::new(false));
        let err = Kept::errors();
        let ready = ready(&to, begun.record.id.clone(), offered);
        let (beside, reader, unpack) = match ready {
            Ok((beside, root)) => {
                let (reader, writer) = io::pipe()
                    .map_err(|e| Refusal::internal(format!("A stream cannot be made: {e}")))?;
                let out = Sink {
                    file: None,
                    also: Some(Box::new(writer)),
                };
                session.go(None, out, err.sink());
                let only = (!offered.is_folder).then(|| name_of(&offered.path).to_owned());
                let (progress, stop) = (progress.clone(), stop.clone());
                let unpack = move |reader| {
                    let unpack = Unpack {
                        root,
                        only,
                        is_save,
                        secret,
                        most,
                        progress: &progress,
                        stop: &stop,
                    };
                    unpack.run(BufReader::with_capacity(PIECE, reader))
                };
                (beside, reader, unpack)
            }
            Err(why) => {
                self.end_copy(begun, CopyOutcome::BrokenOff, None)?;
                return Err(why);
            }
        };
        let mut unpacking = spawn_blocking(move || unpack(reader));
        let mut session = Some(session);
        let got = tokio::select! {
            got = &mut unpacking => got,
            () = asked.reaches(1) => {
                stop.store(true, Ordering::Relaxed);
                // Nothing more comes once `ssh` is gone.
                session = None;
                unpacking.await
            }
        };
        let got = got.map_err(|e| Refusal::internal(format!("The files could not be read: {e}")));
        let mut said = String::new();
        if let Some(session) = &mut session {
            // What it says about an error is on its way. A server that never ends is not waited for.
            let _ = timeout(access.limits.answer, session.ends()).await;
            said = session.said();
        }
        drop(session);
        let said = [err.take_text(), said].join("\n");
        steps::reached("pull.unpacked");
        let placed = got.and_then(|got| {
            if asked.times() > 0 {
                return Err(stopped());
            }
            let got = got.map_err(|bad| refused(bad, &said))?;
            put_in_place(&beside.0, &to, offered)?;
            Ok(got)
        });
        steps::reached("pull.placed");
        drop(beside);
        match placed {
            Ok(Got {
                files,
                bytes,
                left_out,
            }) => Ok(Pulled {
                record: self.end_copy(begun, CopyOutcome::Whole, Some(Size { files, bytes }))?,
                from: offered.path.clone(),
                to,
                files,
                bytes,
                left_out,
            }),
            Err(why) => {
                self.end_copy(begun, CopyOutcome::BrokenOff, None)?;
                Err(why)
            }
        }
    }
}

/// Makes the folder that takes the files in, and opens it.
fn ready(
    to: &Path,
    id: RecordId,
    offered: &Offered,
) -> Result<(Beside, std::os::fd::OwnedFd), Refusal> {
    let path = beside(to, &id);
    let cannot = |e: io::Error| {
        Refusal::new(
            Cause::CopyBroken,
            format!("Nothing can be written beside {}: {e}", to.display()),
            "Name a folder here that you may write to",
        )
    };
    let mut private = DirBuilder::new();
    private.mode(FOLDER_MODE).create(&path).map_err(cannot)?;
    let beside = Beside(path);
    let files = beside.0.join(FILES);
    fs::create_dir(&files).map_err(cannot)?;
    debug_assert!(offered.is_folder || !name_of(&offered.path).is_empty());
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let root = open(&files, flags, Mode::empty()).map_err(|e| cannot(e.into()))?;
    Ok((beside, root))
}

/// The one step that makes the copy visible. It never replaces anything but an empty folder.
fn put_in_place(beside: &Path, to: &Path, offered: &Offered) -> Result<(), Refusal> {
    let files = beside.join(FILES);
    if offered.is_folder {
        name_it(&files, to, true)
    } else {
        name_it(&files.join(name_of(&offered.path)), to, false)
    }
}

/// Gives a pull that is whole another name here, in one step. It never replaces anything but an empty folder. After a
/// crash in the middle it can be done again.
pub fn rename_pulled(from: &Path, to: &Path) -> Result<(), Refusal> {
    let is_folder = fs::symlink_metadata(from).is_ok_and(|its| its.is_dir());
    let id = |path: &Path| fs::symlink_metadata(path).map(|its| (its.dev(), its.ino()));
    // Both names of one file stand there when a crash came between the two steps for a file.
    let is_done = !is_folder && id(from).is_ok_and(|one| id(to).is_ok_and(|other| one == other));
    if !is_done {
        name_it(from, to, is_folder)?;
    }
    if !is_folder {
        let _ = fs::remove_file(from);
    }
    Ok(())
}

fn name_it(from: &Path, to: &Path, is_folder: bool) -> Result<(), Refusal> {
    let done = if is_folder {
        fs::rename(from, to)
    } else {
        // A second name is refused when something stands there, and a move is not.
        match fs::hard_link(from, to) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists && !to.exists() => {
                fs::rename(from, to)
            }
            done => done,
        }
    };
    done.map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists
        | io::ErrorKind::DirectoryNotEmpty
        | io::ErrorKind::NotADirectory => in_the_way(to),
        _ => Refusal::new(
            Cause::CopyBroken,
            format!(
                "The files are here, and they could not take the name {}: {e}",
                to.display()
            ),
            "Name another folder here",
        ),
    })
}

impl Fetch<'_> {
    /// The real path that it would take here, or why it may not. It changes nothing, and asks no server.
    pub fn place(&self) -> Result<PathBuf, Refusal> {
        let from = self.from.to_str();
        let from = from.filter(|from| !from.chars().any(char::is_control));
        target(from.ok_or_else(no_plain_text)?, self.to)
    }
}

fn no_plain_text() -> Refusal {
    usage("The path on the server is no plain text".to_owned())
}

/// The real path here. It is new, or an empty folder, and it never becomes a part of a git folder.
fn target(from: &str, to: Option<&Path>) -> Result<PathBuf, Refusal> {
    let to = place(from, to)?;
    if to.iter().any(is_git) {
        return Err(usage(format!(
            "{} belongs to git itself, and what a server sends never goes there",
            to.display()
        )));
    }
    Ok(to)
}

fn place(from: &str, to: Option<&Path>) -> Result<PathBuf, Refusal> {
    let to = match to {
        Some(to) => to,
        None => {
            // The name that was asked for, and not one that the server gives.
            let name = Path::new(from).file_name().filter(|name| *name != "~");
            Path::new(name.ok_or_else(|| usage(format!("{} has no name for here", clean(from))))?)
        }
    };
    if fs::symlink_metadata(to).is_err() {
        let name = to.file_name().filter(|name| !name.is_empty());
        let name = name.ok_or_else(|| usage(format!("{} is no new name", to.display())))?;
        let parent = to.parent().filter(|parent| !parent.as_os_str().is_empty());
        let parent = parent.unwrap_or(Path::new("."));
        let real = fs::canonicalize(parent).ok().filter(|real| real.is_dir());
        return real.map(|real| real.join(name)).ok_or_else(|| {
            Refusal::new(
                Cause::Usage,
                format!("The folder {} is not here", parent.display()),
                format!("Make it first: mkdir -p {}", parent.display()),
            )
        });
    }
    let real = fs::canonicalize(to).map_err(|_| in_the_way(to))?;
    if env::current_dir().is_ok_and(|here| here == real) {
        return Err(usage(format!(
            "{} is the folder that you are in, and the copy would take its place",
            to.display()
        )));
    }
    let is_empty = fs::read_dir(&real).is_ok_and(|mut all| all.next().is_none());
    if is_empty {
        Ok(real)
    } else {
        Err(in_the_way(to))
    }
}

/// The most that is taken, from what the server says first and from the room that is here.
fn most(offered: &Offered, to: &Path) -> Result<Most, Refusal> {
    let refused = |what: String| {
        Refusal::new(
            Cause::CopyBroken,
            format!("{what}. Nothing was copied"),
            "Pull a smaller part of it, or make room here",
        )
    };
    if offered.entries > MOST_ENTRIES {
        return Err(refused(format!(
            "The folder on the server holds {} files, and more than {MOST_ENTRIES} do not go in one copy",
            offered.entries
        )));
    }
    let disk = statvfs(to.parent().unwrap_or(to));
    let disk = disk.map_err(|e| refused(format!("The free space here cannot be read: {e}")))?;
    let free = disk.f_bavail.saturating_mul(disk.f_frsize);
    if offered.bytes >= free {
        return Err(refused(format!(
            "The server's files hold {}, and only {} are free here",
            bytes(offered.bytes),
            bytes(free)
        )));
    }
    let more = offered.bytes / 10 + MORE_BYTES;
    Ok(Most {
        bytes: offered.bytes.saturating_add(more).min(free),
        entries: offered.entries + offered.entries / 10 + MORE_ENTRIES,
    })
}
