//! The system's own `ssh` and `ssh-keygen`. anyrig brings none and has no cryptography for them either.

use std::{env, io, os::unix::fs::PermissionsExt, path::PathBuf, process::Stdio, time::Duration};

use anyrig_types::cause::{Cause, Refusal};
use tokio::process::Command;

pub(crate) const SSH: &str = "ssh";
pub(crate) const KEYGEN: &str = "ssh-keygen";

/// The first program with this name in the person's `PATH`.
pub(crate) fn find(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut all = env::split_paths(&path).map(|folder| folder.join(name));
    all.find(|file| {
        let its = file.metadata();
        its.is_ok_and(|its| its.is_file() && its.permissions().mode() & 0o111 != 0)
    })
}

/// Refuses when one of the two is missing, before anything is started that needs them.
pub fn check() -> Result<(), Refusal> {
    for name in [SSH, KEYGEN] {
        if find(name).is_none() {
            return Err(missing(name));
        }
    }
    Ok(())
}

fn missing(name: &str) -> Refusal {
    Refusal::new(
        Cause::NoSsh,
        format!("This computer has no {name}, and anyrig uses the system's own"),
        "Install the OpenSSH client, such as the package openssh-client, then try again",
    )
}

pub(crate) fn not_started(name: &str, error: &io::Error) -> Refusal {
    if error.kind() == io::ErrorKind::NotFound {
        return missing(name);
    }
    Refusal::new(
        Cause::NoSsh,
        format!("The system's {name} could not be started: {error}"),
        "Look at why it cannot run, then try again",
    )
}

/// What one of them said when it was done.
pub(crate) struct Done {
    /// Whether it ended in time and well.
    pub(crate) is_good: bool,
    pub(crate) out: String,
    pub(crate) err: String,
}

/// Runs a command to its end, or until it has taken too long, and gives what it said.
pub(crate) async fn run(mut command: Command, most: Duration) -> Result<Done, Refusal> {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    run_as_it_is(command, most).await
}

/// The same, with its output going where the command says.
pub(crate) async fn run_as_it_is(mut command: Command, most: Duration) -> Result<Done, Refusal> {
    let name = command.as_std().get_program().to_string_lossy();
    let name = name.into_owned();
    command
        .stdin(Stdio::null())
        // Away from the terminal, whose Ctrl+C would break it off halfway.
        .process_group(0)
        .kill_on_drop(true);
    let child = command.spawn().map_err(|e| not_started(&name, &e))?;
    let Ok(output) = tokio::time::timeout(most, child.wait_with_output()).await else {
        return Ok(Done {
            is_good: false,
            out: String::new(),
            err: format!("it took longer than {} seconds", most.as_secs()),
        });
    };
    let output = output.map_err(|e| not_started(&name, &e))?;
    Ok(Done {
        is_good: output.status.success(),
        out: String::from_utf8_lossy(&output.stdout).into_owned(),
        err: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}
