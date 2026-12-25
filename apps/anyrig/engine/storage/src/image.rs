//! What an image is built from: a folder with `setup.sh` that the person wrote, by the hash of all that is in it.

use std::{fs, os::unix::ffi::OsStrExt, os::unix::fs::PermissionsExt, path::Path};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::What,
    record::Record,
};
use sha2::{Digest, Sha256};

use crate::{Keeping, kept_of, not_kept};

/// The script that every recipe has. It runs as root on a new server.
pub const SETUP: &str = "setup.sh";
/// A recipe is a few scripts and settings. More than this is data, which belongs into a bucket.
const MOST: u64 = 100 << 20;

fn unreadable(path: &Path, e: &std::io::Error) -> Refusal {
    Refusal::new(
        Cause::Usage,
        format!("{} cannot be read: {e}", path.display()),
        "Look at the folder of the recipe",
    )
}

/// The SHA-256 of everything in this folder: each path, whether it may run, and what is in it. An image whose recipe
/// has another one by now is not what the folder says.
pub fn recipe_hash(folder: &Path) -> Result<String, Refusal> {
    if !folder.join(SETUP).is_file() {
        return Err(Refusal::new(
            Cause::Usage,
            format!("There is no {SETUP} in {}", folder.display()),
            format!("Write the steps of the image into {SETUP}. It runs as root on a new server"),
        ));
    }
    let mut hash = Sha256::new();
    let mut size = 0;
    add(&mut hash, &mut size, folder, folder)?;
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn add(hash: &mut Sha256, size: &mut u64, root: &Path, folder: &Path) -> Result<(), Refusal> {
    let read = fs::read_dir(folder).map_err(|e| unreadable(folder, &e))?;
    let mut paths = Vec::new();
    for one in read {
        paths.push(one.map_err(|e| unreadable(folder, &e))?.path());
    }
    // A folder gives its files in any order.
    paths.sort();
    for path in paths {
        let about = fs::symlink_metadata(&path).map_err(|e| unreadable(&path, &e))?;
        let name = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .as_os_str()
            .as_bytes();
        // The length stands before each part, so two different folders never read the same.
        hash.update((name.len() as u64).to_be_bytes());
        hash.update(name);
        if about.is_dir() {
            hash.update(b"d");
            add(hash, size, root, &path)?;
        } else if about.is_symlink() {
            let target = fs::read_link(&path).map_err(|e| unreadable(&path, &e))?;
            let target = target.as_os_str().as_bytes();
            hash.update(b"l");
            hash.update((target.len() as u64).to_be_bytes());
            hash.update(target);
        } else {
            *size += about.len();
            if *size > MOST {
                return Err(Refusal::new(
                    Cause::Usage,
                    format!("The recipe in {} holds more than 100 MiB", root.display()),
                    "Keep data in a bucket, and let setup.sh fetch what it needs",
                ));
            }
            let text = fs::read(&path).map_err(|e| unreadable(&path, &e))?;
            let runs = about.permissions().mode() & 0o100 != 0;
            hash.update(if runs { b"x" } else { b"f" });
            hash.update((text.len() as u64).to_be_bytes());
            hash.update(&text);
        }
    }
    Ok(())
}

impl Keeping<'_> {
    /// The open images that were built for this name of the person's list, newest first.
    pub fn built(&self, list_name: &str) -> Result<Vec<Record>, Refusal> {
        let mut all = self.store.list(true)?.sound;
        all.retain(|record| {
            record.owner == *self.node
                && record.kept().is_some_and(|kept| {
                    let built = kept.built.as_ref();
                    kept.what == What::Image
                        && built.is_some_and(|built| built.list_name == list_name)
                })
        });
        all.sort_by(|a, b| b.id.cmp(&a.id));
        Ok(all)
    }

    /// Writes down that a server from this image has answered, proved its end and passed the check.
    pub fn is_tried(&self, id: &RecordId) -> Result<Record, Refusal> {
        let _lock = self.lock(id)?;
        let Some(anyrig_store::Row::Sound(record)) = self.read(id)? else {
            return Err(not_kept(id));
        };
        let mut record = *record;
        if kept_of(&record)?.built.is_none() {
            return Err(not_kept(id));
        }
        self.keep(&mut record, |kept| {
            if let Some(built) = &mut kept.built {
                built.is_tried = true;
            }
        })?;
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image counts as the one of its recipe only while nothing in the folder has changed.
    #[test]
    fn every_change_of_a_recipe_shows() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path();
        assert_eq!(
            recipe_hash(path).expect_err("no script").cause,
            Cause::Usage
        );
        fs::write(path.join(SETUP), "true\n").expect("written");
        let first = recipe_hash(path).expect("a hash");
        assert_eq!(recipe_hash(path), Ok(first.clone()));
        fs::write(path.join("more"), "").expect("written");
        let second = recipe_hash(path).expect("a hash");
        assert_ne!(first, second);
        fs::rename(path.join("more"), path.join("mor")).expect("renamed");
        assert_ne!(recipe_hash(path).expect("a hash"), second);
    }
}
