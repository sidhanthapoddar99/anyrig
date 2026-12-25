//! Files and folders that only their owner can read.

use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

use anyrig_types::cause::{Cause, Refusal};

pub const FOLDER_MODE: u32 = 0o700;
pub const FILE_MODE: u32 = 0o600;
/// The permission bits of the group and of everybody else.
const OTHERS: u32 = 0o077;
const OWNER_WRITES: u32 = 0o200;

/// A refusal about a path in the home.
pub fn refusal(path: &Path, what: &str, error: &io::Error) -> Refusal {
    Refusal::new(
        Cause::Home,
        format!("{} could not be {what}: {error}", path.display()),
        "Check the folder's owner, its permissions and the free space on its disk",
    )
}

/// Makes `path` with permissions 700 when it is missing, then checks that it is a real folder, owned by
/// this user and closed to everybody else. A link is refused, because whoever made it chose where
/// anyrig's keys would go.
pub fn private_folder(path: &Path) -> Result<(), Refusal> {
    match DirBuilder::new().mode(FOLDER_MODE).create(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(refusal(path, "made", &e)),
    }
    let meta = fs::symlink_metadata(path).map_err(|e| refusal(path, "read", &e))?;
    let shown = path.display();
    if !meta.is_dir() {
        return Err(Refusal::new(
            Cause::Home,
            format!("{shown} is not a real folder"),
            format!("Move it away, or set ANYRIG_HOME to another folder: ls -ld {shown}"),
        ));
    }
    if meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(Refusal::new(
            Cause::Home,
            format!("{shown} belongs to another user"),
            "Set ANYRIG_HOME to a folder of your own",
        ));
    }
    if meta.mode() & OTHERS != 0 {
        return Err(Refusal::new(
            Cause::Home,
            format!(
                "Other users can open {shown} (permissions {:o})",
                meta.mode() & 0o777
            ),
            format!("chmod 700 {shown}"),
        ));
    }
    Ok(())
}

/// Reads a file, and `None` when there is none. A link, or a file other users can read, is refused.
pub fn read_private(path: &Path) -> Result<Option<Vec<u8>>, Refusal> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(refusal(path, "read", &e)),
    };
    let shown = path.display();
    if !meta.is_file() {
        return Err(Refusal::new(
            Cause::Home,
            format!("{shown} is not a real file"),
            "Move it away",
        ));
    }
    if meta.mode() & OTHERS != 0 {
        return Err(Refusal::new(
            Cause::Home,
            format!(
                "Other users can open {shown} (permissions {:o})",
                meta.mode() & 0o777
            ),
            format!("chmod 600 {shown}"),
        ));
    }
    fs::read(path)
        .map(Some)
        .map_err(|e| refusal(path, "read", &e))
}

/// Reads a file that somebody else may have written, and `None` when there is none. Only a real file of this
/// user with at most `most` bytes is read, and it is opened before it is looked at, so nobody can put another
/// one in its place between the two. The error says what it is instead.
pub fn read_unknown(path: &Path, most: u64) -> Result<Option<Vec<u8>>, String> {
    // Without waiting, because the other end of a pipe may never come.
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let flags = i32::try_from(flags.bits()).unwrap_or_default();
    let file = OpenOptions::new().read(true).custom_flags(flags).open(path);
    let file = match file {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) if fs::symlink_metadata(path).is_ok_and(|meta| meta.is_symlink()) => {
            return Err("it is a link, and it could lead anywhere".to_owned());
        }
        Err(e) => return Err(format!("it cannot be read: {e}")),
    };
    let failed = |e: io::Error| format!("it cannot be read: {e}");
    let meta = file.metadata().map_err(failed)?;
    if !meta.is_file() {
        return Err("it is not a file".to_owned());
    }
    if meta.uid() != rustix::process::geteuid().as_raw() {
        return Err("it belongs to another user".to_owned());
    }
    let mut content = Vec::new();
    file.take(most + 1)
        .read_to_end(&mut content)
        .map_err(failed)?;
    if content.len() as u64 > most {
        return Err(format!("it is larger than {most} bytes"));
    }
    Ok(Some(content))
}

/// Writes the whole file or nothing: the content goes to a new file beside it, reaches the disk, and
/// takes the old file's place in one step.
pub fn write_private(path: &Path, content: &[u8]) -> Result<(), Refusal> {
    write_if(path, content, || Ok(true)).map(drop)
}

/// Writes a file that a person edits too, and only when it still holds `old`. False says that it holds
/// something else by now, and then it stays as it is. A file its owner closed to writing is refused.
pub fn replace_private(path: &Path, old: Option<&[u8]>, content: &[u8]) -> Result<bool, Refusal> {
    if fs::symlink_metadata(path).is_ok_and(|meta| meta.mode() & OWNER_WRITES == 0) {
        let shown = path.display();
        return Err(Refusal::new(
            Cause::Home,
            format!("{shown} is closed to writing, so anyrig leaves it as it is"),
            format!("Open it if anyrig may change it: chmod 600 {shown}"),
        ));
    }
    write_if(path, content, || Ok(read_private(path)?.as_deref() == old))
}

/// Asks `may` as late as possible: the new file is on the disk, and only the rename is left.
fn write_if(
    path: &Path,
    content: &[u8],
    may: impl Fn() -> Result<bool, Refusal>,
) -> Result<bool, Refusal> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.new", std::process::id()));
    let new = path.with_file_name(name);
    let write = || -> io::Result<()> {
        // A file left by a killed program of the same process ID is only half a file.
        match fs::remove_file(&new) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(FILE_MODE)
            .open(&new)?;
        file.write_all(content)?;
        file.sync_all()
    };
    let take_its_place = || -> io::Result<()> {
        fs::rename(&new, path)?;
        // The rename is only safe once the folder that names the file has reached the disk too.
        path.parent()
            .map_or(Ok(()), |folder| File::open(folder)?.sync_all())
    };
    let written = write()
        .map_err(|e| refusal(path, "written", &e))
        .and_then(|()| may())
        .and_then(|may| {
            if may {
                take_its_place().map_err(|e| refusal(path, "written", &e))?;
            }
            Ok(may)
        });
    if !matches!(written, Ok(true)) {
        let _ = fs::remove_file(&new);
    }
    written
}

/// Removes a file. One that is gone already is fine.
pub fn remove(path: &Path) -> Result<(), Refusal> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(refusal(path, "deleted", &e)),
        _ => Ok(()),
    }
}

/// Closes an existing file to everybody but its owner.
pub fn make_private(path: &Path) -> Result<(), Refusal> {
    fs::set_permissions(path, fs::Permissions::from_mode(FILE_MODE))
        .map_err(|e| refusal(path, "closed to others", &e))
}
