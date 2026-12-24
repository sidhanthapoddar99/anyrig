use std::{
    fs, io,
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyrig_types::{
    answer::Version,
    cause::{Cause, Refusal},
};
use schemars::JsonSchema;
use serde::Serialize;
use tokio::signal::unix::{SignalKind, signal};

use crate::{
    VERSION,
    commands::update,
    output::{Answer, Output},
};

/// How often the service looks whether an update has replaced its program.
const BETWEEN_LOOKS: Duration = Duration::from_secs(1);

/// Where the service answers. It is said once, when the service is ready.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Serving {
    pub(crate) url: String,
    pub(crate) port: u16,
}

impl Answer for Serving {
    fn text(&self) -> String {
        format!("anyrig is at {}. Stop it with Ctrl+C", self.url)
    }
}

pub(crate) fn run(port: u16, output: Output) -> Result<(), Refusal> {
    // Read before anything can replace it. Afterwards the system gives no usable path for this process.
    let program = update::program()?;
    match serve(port, &program, output)? {
        None => Ok(()),
        Some(port) => {
            output.note("restarting on the new version");
            let mut next = Command::new(&program);
            next.args(["serve", "--port", &port.to_string()]);
            if output.json {
                next.arg("--json");
            }
            // It takes this process's place, so whoever started the service still holds it.
            Err(failed(next.exec()))
        }
    }
}

/// Serves until it is stopped, or until its program was replaced. Then it gives the port to go on with.
fn serve(port: u16, program: &Path, output: Output) -> Result<Option<u16>, Refusal> {
    let runtime = tokio::runtime::Runtime::new().map_err(failed)?;
    runtime.block_on(async {
        let listener = anyrig_service::listen(port).await.map_err(|e| {
            Refusal::new(
                Cause::Usage,
                format!("Port {port} cannot be used: {e}"),
                "Give another one, or leave --port out for any free one",
            )
        })?;
        // Taken before the address is said, so whoever reads it can stop the service at once.
        let mut end = signal(SignalKind::terminate()).map_err(failed)?;
        let mut interrupt = signal(SignalKind::interrupt()).map_err(failed)?;
        let was_replaced = Arc::new(AtomicBool::new(false));
        let (seen, watched, old) = (was_replaced.clone(), program.to_owned(), file(program));
        let stop = async move {
            tokio::select! {
                _ = end.recv() => {}
                _ = interrupt.recv() => {}
                () = replaced(watched, old) => seen.store(true, Ordering::Relaxed),
            }
        };
        let port = listener.local_addr().map_err(failed)?.port();
        output.answer(&Serving {
            url: format!("http://127.0.0.1:{port}"),
            port,
        })?;
        anyrig_service::run(listener, Version::of(VERSION), stop)
            .await
            .map_err(failed)?;
        Ok(was_replaced.load(Ordering::Relaxed).then_some(port))
    })
}

/// Done once another file stands where the program was. A missing one was uninstalled, and the service
/// goes on until it is stopped.
async fn replaced(program: PathBuf, old: Option<(u64, u64)>) {
    loop {
        tokio::time::sleep(BETWEEN_LOOKS).await;
        let now = file(&program);
        if now.is_some() && now != old {
            return;
        }
    }
}

/// Which file it is, whatever its name.
fn file(path: &Path) -> Option<(u64, u64)> {
    fs::metadata(path).ok().map(|meta| (meta.dev(), meta.ino()))
}

fn failed(e: io::Error) -> Refusal {
    Refusal::internal(format!("The service stopped: {e}"))
}
