//! Puts a release in the place of the installed program, or removes the program. A new program is made
//! and checked in a private folder beside the old one, so the last step is one rename.

use crate::error::{Error, Result};
use crate::fetch;
use crate::find::{self, Release};
use crate::source::Source;
use crate::state::State;
use semver::Version;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const PROGRAM: &str = "anyrig";
/// The start of the name of the folder an update works in, beside the program.
const WORK: &str = ".anyrig-update-";
/// A work folder older than this was left by an update that was killed.
const STALE: Duration = Duration::from_secs(60 * 60);

/// What an update did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The program was replaced. One that runs already goes on as `from` until it is started again.
    Updated { from: Version, to: Version },
    /// Nothing changed: no release is newer.
    Newest,
    /// Nothing changed: the program is at the version it is pinned to.
    Pinned,
}

/// Whether a download shows its progress on stderr.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Bar,
    Quiet,
}

/// Brings `program` to the newest release, or to the pinned one. Without a pin it never goes back to
/// an older version. With one it does, because a person asked for exactly that version.
///
/// To pin, set `state.pinned`, call this, and store the state only when it returned no error, so a
/// version that does not exist is never pinned.
pub fn update(
    source: &Source,
    state: &State,
    current: &Version,
    program: &Path,
    progress: Progress,
) -> Result<Outcome> {
    let release = match &state.pinned {
        Some(pinned) if pinned == current => return Ok(Outcome::Pinned),
        Some(pinned) => find::named(pinned)?,
        None => find::newest(source)?,
    };
    if state.pinned.is_none() && release.version <= *current {
        return Ok(Outcome::Newest);
    }
    install(source, &release, program, progress)?;
    Ok(Outcome::Updated {
        from: current.clone(),
        to: release.version,
    })
}

/// Removes the installed program and nothing else, and gives the path it had. The home stays. It
/// refuses a file that is not called `anyrig`, because a wrong path must never cost a person a file.
pub fn remove(program: &Path) -> Result<PathBuf> {
    let program = real(program)?;
    if program.file_name().is_none_or(|name| name != PROGRAM) || !program.is_file() {
        return Err(Error::NotPlaced(format!(
            "{} is not the anyrig program, so it was not removed",
            program.display()
        )));
    }
    fs::remove_file(&program).map_err(|error| {
        Error::NotPlaced(format!(
            "{} could not be removed: {error}",
            program.display()
        ))
    })?;
    Ok(program)
}

fn install(source: &Source, release: &Release, program: &Path, progress: Progress) -> Result<()> {
    let sum = find::sum(source, release)?;
    let program = real(program)?;
    let dir = program.parent().unwrap_or(Path::new("/"));
    let refused = |error: io::Error| {
        Error::NotPlaced(format!("{} cannot be changed: {error}", dir.display()))
    };
    let mode = fs::metadata(&program).map_err(refused)?.permissions();
    sweep(dir);
    let work = tempfile::Builder::new()
        .prefix(WORK)
        .tempdir_in(dir)
        .map_err(refused)?;
    let archive = work.path().join(&release.archive);
    let url = source.file(&release.version, &release.archive);
    fetch::download(source, &url, &archive, progress == Progress::Bar)?;
    check_sum(&archive, release, &sum)?;
    let new = unpack(&archive, work.path())?;
    // Its bytes are on disk before its name changes, so a power cut leaves no empty program.
    fs::set_permissions(&new, mode)
        .and_then(|()| File::open(&new)?.sync_all())
        .map_err(refused)?;
    check_version(&new, release, work.path())?;
    fs::rename(&new, &program).map_err(refused)?;
    // The new program is in place, whatever this flush says.
    drop(File::open(dir).and_then(|dir| dir.sync_all()));
    Ok(())
}

/// The file a path leads to. So a link to the program stays a link.
fn real(program: &Path) -> Result<PathBuf> {
    program.canonicalize().map_err(|error| {
        Error::NotPlaced(format!("{} could not be found: {error}", program.display()))
    })
}

/// Clears the work folders that killed updates left. One that is in use is minutes old at most.
fn sweep(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(WORK);
        let since = entry.metadata().and_then(|meta| meta.modified());
        let old = since.is_ok_and(|at| at.elapsed().is_ok_and(|age| age >= STALE));
        if ours && old {
            drop(fs::remove_dir_all(entry.path()));
        }
    }
}

fn check_sum(archive: &Path, release: &Release, sum: &str) -> Result<()> {
    let bytes = fs::read(archive).map_err(|error| {
        Error::NotPlaced(format!("{} could not be read: {error}", archive.display()))
    })?;
    let digest = Sha256::digest(&bytes);
    let have: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    match have == sum {
        true => Ok(()),
        false => Err(Error::Mismatch(format!(
            "{} is not the file the release names: its SHA-256 is {have}, not {sum}. Nothing was \
             changed",
            release.archive
        ))),
    }
}

/// The program out of the archive.
fn unpack(archive: &Path, work: &Path) -> Result<PathBuf> {
    let failed =
        |why: String| Error::Mismatch(format!("{} did not unpack: {why}", archive.display()));
    // `o` leaves the file to whoever updates, root included.
    let mut tar = Command::new("tar");
    tar.arg("-xozf")
        .arg(archive)
        .arg("-C")
        .arg(work)
        .arg(PROGRAM);
    let done = tar.output().map_err(|error| failed(error.to_string()))?;
    if !done.status.success() {
        let said = String::from_utf8_lossy(&done.stderr);
        return Err(failed(said.trim().to_owned()));
    }
    let new = work.join(PROGRAM);
    match new.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        true => Ok(new),
        false => Err(failed(format!("it holds no file called {PROGRAM}"))),
    }
}

/// Starts the new program once, so one that does not run here is never put in place. It gets a home of
/// its own, so a try never touches the real one.
fn check_version(new: &Path, release: &Release, work: &Path) -> Result<()> {
    let mut start = Command::new(new);
    start.arg("--version").env("ANYRIG_HOME", work.join("home"));
    let does_not_start = |why: String| {
        Error::Mismatch(format!(
            "the new program does not start here: {why}. Nothing was changed"
        ))
    };
    let done = start
        .output()
        .map_err(|error| does_not_start(error.to_string()))?;
    if !done.status.success() {
        let said = String::from_utf8_lossy(&done.stderr);
        return Err(does_not_start(format!("{} {}", done.status, said.trim())));
    }
    let said = String::from_utf8_lossy(&done.stdout);
    match said.trim() == format!("{PROGRAM} {}", release.version) {
        true => Ok(()),
        false => Err(Error::Mismatch(format!(
            "the release holds `{}`, not {PROGRAM} {}. Nothing was changed",
            said.trim(),
            release.version
        ))),
    }
}
