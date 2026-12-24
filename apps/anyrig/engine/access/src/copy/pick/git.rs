//! What git says about a folder.

use std::{
    env,
    ffi::OsString,
    fs, io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyrig_types::cause::{Cause, Refusal};

/// Whether some folder on the way up belongs to git. From then on only git may say what goes: without its
/// answer, everything that it ignores would go too.
pub(super) fn is_in_git(folder: &Path) -> bool {
    let mut all = folder.ancestors();
    all.any(|folder| fs::symlink_metadata(folder.join(".git")).is_ok())
}

/// Git's answer about this folder. What another git told its own programs, such as a hook, would send it to
/// another repository, so it does not get to see that.
pub(super) fn git(folder: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(folder).stdin(Stdio::null());
    for (name, _) in env::vars_os() {
        let its = name.as_bytes();
        if its.starts_with(b"GIT_") && !its.starts_with(b"GIT_CONFIG") && its != b"GIT_EXEC_PATH" {
            command.env_remove(name);
        }
    }
    command
}

fn no_git(error: &io::Error) -> Refusal {
    Refusal::new(
        Cause::Usage,
        format!("The folder is in a git checkout, and git could not be started: {error}"),
        "Install git, because it says which files are ignored",
    )
}

fn refused_by_git(folder: &Path, said: &[u8]) -> Refusal {
    let said = String::from_utf8_lossy(said);
    let said = said.trim().trim_start_matches("fatal: ");
    let first = said.lines().next().unwrap_or("it gave no reason");
    Refusal::new(
        Cause::Usage,
        format!(
            "git does not say which files belong to {}: {first}",
            folder.display()
        ),
        format!("Look at what it says: git -C {} status", folder.display()),
    )
}

/// Whether git leaves this folder out as a whole.
pub(super) fn git_ignores(folder: &Path) -> Result<bool, Refusal> {
    let mut command = git(folder);
    command.args(["check-ignore", "-q", "--"]).arg(folder);
    let done = command.output().map_err(|e| no_git(&e))?;
    match done.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(refused_by_git(folder, &done.stderr)),
    }
}

/// The paths below this folder that git tracks or would add.
pub(super) fn git_lists(folder: &Path) -> Result<Vec<PathBuf>, Refusal> {
    let mut command = git(folder);
    command.args([
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ]);
    let done = command.args(["--", "."]).output().map_err(|e| no_git(&e))?;
    if !done.status.success() {
        return Err(refused_by_git(folder, &done.stderr));
    }
    let names = done.stdout.split(|byte| *byte == 0);
    let mut names: Vec<_> = names
        .filter(|name| !name.is_empty())
        // A repository inside is listed with a slash behind its name.
        .map(|name| name.strip_suffix(b"/").unwrap_or(name).to_vec())
        .map(|name| PathBuf::from(OsString::from_vec(name)))
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}
