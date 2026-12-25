//! The disks that are kept: copies of what lies on a server, as files beside the cloud.

use std::{
    fs, io,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

/// What of a server's folder is its disk. The rest of it, such as `/run`, is only there while it runs.
const PARTS: [&str; 2] = ["root/etc", "home"];

/// Copies the disk in the folder of one server, or of a kept one, into another folder.
pub(crate) fn copy(from: &Path, to: &Path) {
    for part in PARTS {
        let source = from.join(part);
        if source.is_dir() {
            all(&source, &to.join(part), from, to).expect("the disk is copied");
        }
    }
}

fn all(from: &Path, to: &Path, old: &Path, new: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    // As on a real disk. sshd takes no key from a folder that others can write to.
    fs::set_permissions(to, fs::metadata(from)?.permissions())?;
    for one in fs::read_dir(from)? {
        let one = one?;
        let (source, target) = (one.path(), to.join(one.file_name()));
        let kind = one.file_type()?;
        if kind.is_dir() {
            all(&source, &target, old, new)?;
        } else if kind.is_symlink() {
            // Its links name the whole path here, and on a real disk they name one inside the server.
            let leads = fs::read_link(&source)?;
            let leads = leads
                .strip_prefix(old)
                .map_or(leads.clone(), |rest| new.join(rest));
            symlink(leads, target)?;
        } else if kind.is_file() {
            fs::copy(&source, &target)?;
        }
    }
    Ok(())
}

/// Whether the disk holds a timer that ends its server. A new server from it is past that time at its first boot.
pub(crate) fn holds_a_timer(disk: &Path) -> bool {
    let units = disk.join("root/etc/systemd/system");
    let all = fs::read_dir(units).into_iter().flatten().flatten();
    all.map(|one| one.file_name().to_string_lossy().into_owned())
        .any(|name| name.starts_with("anyrig-end-") && name.ends_with(".timer"))
}

/// Where the kept disk with this ID lies.
pub(crate) fn place(cloud: &Path, id: &str) -> PathBuf {
    cloud.join("fake-disks").join(id)
}
