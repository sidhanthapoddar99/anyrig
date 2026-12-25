//! The two programs of Google that anyrig asks: `gcloud`, which holds the login, and `colab`, which reads the
//! balance. anyrig installs neither, and hands them nothing but fixed words.

use std::{
    env, fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyrig_provider_contract::{Failure, FailureKind};
use tokio::{process::Command, time::timeout};

/// Where they are, for a test. Without a path the one from `PATH` is taken.
#[derive(Clone, Debug, Default)]
pub struct Programs {
    pub gcloud: Option<PathBuf>,
    pub colab: Option<PathBuf>,
}

/// What a program printed. It has no `Debug`, because a login can stand in it.
pub(crate) struct Printed {
    pub(crate) is_good: bool,
    pub(crate) out: String,
    pub(crate) error: String,
}

/// The program's full path. A build for tests takes only one that a test named, so that it never asks for the
/// login of whoever runs the tests.
pub(crate) fn place(named: Option<&Path>, name: &str) -> Option<PathBuf> {
    if let Some(path) = named {
        return Some(path.to_owned());
    }
    if cfg!(any(test, feature = "only-here")) {
        return None;
    }
    let is_program = |path: &PathBuf| {
        fs::metadata(path)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    // A relative folder in `PATH` can be the folder of a cloned project.
    let folders = env::var_os("PATH")?;
    let mut paths = env::split_paths(&folders)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(name));
    paths.find(is_program)
}

/// Runs a program without anybody to answer its questions, and ends it when it takes too long.
pub(crate) async fn run(
    program: &Path,
    args: &[&str],
    folder: Option<&Path>,
    most: Duration,
) -> Result<Printed, Failure> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        // It names another login than the one that was asked for.
        .env_remove("GOOGLE_APPLICATION_CREDENTIALS")
        // Colours would stand between the letters that are read.
        .env("NO_COLOR", "1")
        .env("TERM", "dumb");
    if let Some(folder) = folder {
        command.env("CLOUDSDK_CONFIG", folder);
        // These are about the person's other work with gcloud, and would win over what stands in this folder.
        for name in [
            "CLOUDSDK_ACTIVE_CONFIG_NAME",
            "CLOUDSDK_CORE_PROJECT",
            "CLOUDSDK_AUTH_IMPERSONATE_SERVICE_ACCOUNT",
        ] {
            command.env_remove(name);
        }
    }
    let shown = program.display();
    let no = |why: String| Failure::new(FailureKind::Unreachable, why);
    let output = match timeout(most, command.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(why)) if why.kind() == io::ErrorKind::NotFound => {
            return Err(no(format!("{shown} is not there any more")));
        }
        Ok(Err(why)) => return Err(no(format!("{shown} cannot be started: {why}"))),
        Err(_) => {
            let seconds = most.as_secs();
            return Err(no(format!("{shown} did not end within {seconds} seconds")));
        }
    };
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Ok(Printed {
        is_good: output.status.success(),
        out: text(&output.stdout),
        error: text(&output.stderr),
    })
}
