//! Files and folders that only their owner can read.

use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

use anyrig_types::cause::{Cause, Refusal};

pub const FOLDER_MODE: u32 = 0o700;
pub const FILE_MODE: u32 = 0o600;
/// The permission bits of the group and of everybody else.
const OTHERS: u32 = 0o077;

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

/// Writes the whole file or nothing: the content goes to a new file beside it, reaches the disk, and
/// takes the old file's place in one step.
pub fn write_private(path: &Path, content: &[u8]) -> Result<(), Refusal> {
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
        file.sync_all()?;
        fs::rename(&new, path)?;
        // The rename is only safe once the folder that names the file has reached the disk too.
        path.parent()
            .map_or(Ok(()), |folder| File::open(folder)?.sync_all())
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&new);
        refusal(path, "written", &e)
    })
}

/// Closes an existing file to everybody but its owner.
pub fn make_private(path: &Path) -> Result<(), Refusal> {
    fs::set_permissions(path, fs::Permissions::from_mode(FILE_MODE))
        .map_err(|e| refusal(path, "closed to others", &e))
}
