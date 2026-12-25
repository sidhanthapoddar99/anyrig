use std::{
    fs, io,
    net::TcpListener,
    os::{
        fd::{AsFd, OwnedFd},
        unix::{fs::MetadataExt, process::CommandExt},
    },
    path::Path,
    process::Command,
    sync::Arc,
    time::Duration,
};

use anyrig_actions::jobs::Jobs;
use anyrig_base::home::Home;
use anyrig_config::Place;
use anyrig_service::{App, HandedOver, SignIn};
use anyrig_types::{
    answer::Version,
    cause::{Cause, Refusal},
};
use schemars::JsonSchema;
use serde::Serialize;
use tokio::{sync::oneshot, time::sleep};

use crate::{
    VERSION,
    commands::{PROVIDERS, last::last_jobs, update},
    output::{Answer, Output},
    signals::Asked,
};

/// How often the service looks whether an update has replaced its program.
const BETWEEN_LOOKS: Duration = Duration::from_secs(1);

/// How long the answers it has begun may take once it stops. Without an end, anybody on this computer
/// could hold the service up with half a request.
const LAST_ANSWERS: Duration = Duration::from_secs(3);

/// Where the service answers. It is said once, when the service is ready.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Serving {
    pub(crate) url: String,
    pub(crate) port: u16,
    /// Signs one browser in. It works once, for 15 minutes. Nothing after an update when a browser was
    /// signed in before it, because its page goes on.
    pub(crate) link: Option<String>,
}

impl Answer for Serving {
    fn text(&self) -> String {
        let sign_in = self.link.as_ref().map_or_else(
            || "The pages that are signed in go on".to_owned(),
            |link| {
                format!("Sign in with this link. It works once, for the next 15 minutes:\n{link}")
            },
        );
        format!("anyrig is at {}. Stop it with Ctrl+C\n{sign_in}", self.url)
    }
}

/// `page` is where the web app is, when it is not the service itself that serves it.
pub(crate) fn run(port: u16, page: Option<&str>, output: Output) -> Result<(), Refusal> {
    // Read before anything can replace it. Afterwards the system gives no usable path for this process.
    let program = update::program()?;
    let inventory = super::inventory()?;
    let home = inventory.home().clone();
    let (listener, before) = port_and_sign_in(&home, port)?;
    let port = listener.local_addr().map_err(failed)?.port();
    let (sign_in, key) = SignIn::open(before)?;
    let sign_in = Arc::new(sign_in);
    // The folder that it was started in, for as long as it runs.
    let place = Place::here().ok();
    let app = App::new(
        Version::of(VERSION),
        inventory,
        sign_in.clone(),
        PROVIDERS,
        place,
    );
    let url = format!("http://127.0.0.1:{port}");
    let ready = Serving {
        // Behind a # because a browser never sends that part to any server.
        link: key.map(|key| format!("{}/#key={key}", page.unwrap_or(&url).trim_end_matches('/'))),
        url,
        port,
    };
    let runtime = tokio::runtime::Runtime::new().map_err(failed)?;
    let keeping = super::keeping::Keeping::begin(home.clone(), output);
    let ended = runtime.block_on(serve(&listener, app, &program, output, &ready));
    if keeping.is_at_work() {
        output.note("ending what a fleet or a pool was just starting");
    }
    keeping.end();
    // Whatever still holds a connection open does not hold up the end.
    runtime.shutdown_background();
    match ended? {
        End::Stopped => Ok(()),
        End::Replaced => {
            output.note("restarting on the new version");
            if let Err(e) = sign_in.hand_over(&home, port) {
                output.note(&format!("open pages have to sign in again: {}", e.message));
            }
            let mut next = Command::new(&program);
            next.args(["serve", "--port", &port.to_string()]);
            if output.json {
                next.arg("--json");
            }
            if let Some(page) = page {
                next.args(["--page", page]);
            }
            // The port goes along, so it is free at no moment.
            next.stdin(OwnedFd::from(listener));
            // It takes this process's place, so whoever started the service still holds it.
            let e = next.exec();
            HandedOver::forget(&home);
            Err(failed(e))
        }
    }
}

/// The port, and the sign-in of the program that this one replaced. Such a program leaves both: the sign-in
/// in a file, and the port that it still held as this one's standard input. The sign-in counts only for that
/// very port, because on any other one the old pages ask somebody else.
fn port_and_sign_in(home: &Home, port: u16) -> Result<(TcpListener, Option<HandedOver>), Refusal> {
    if let Some(before) = HandedOver::take(home)
        && before.port == port
        && let Some(listener) = left_open(port)
    {
        return Ok((listener, Some(before)));
    }
    let listener = anyrig_service::listen(port).map_err(|e| {
        Refusal::new(
            Cause::Usage,
            format!("Port {port} cannot be used: {e}"),
            "Give another one, or leave --port out for any free one",
        )
    })?;
    Ok((listener, None))
}

/// Takes the port from the standard input, and leaves nothing there: a program that anyrig starts would
/// hold the port too.
fn left_open(port: u16) -> Option<TcpListener> {
    let listener = TcpListener::from(io::stdin().as_fd().try_clone_to_owned().ok()?);
    let is_it = listener
        .local_addr()
        .is_ok_and(|at| at.ip().is_loopback() && at.port() == port);
    let nothing = fs::File::open("/dev/null").ok()?;
    rustix::stdio::dup2_stdin(nothing).ok()?;
    is_it.then_some(listener)
}

/// Why the service ended.
enum End {
    Stopped,
    /// Another file stands where its program was.
    Replaced,
}

/// Serves until it is stopped, or until its program was replaced. `ready` says where it answers.
async fn serve(
    listener: &TcpListener,
    app: App,
    program: &Path,
    output: Output,
    ready: &Serving,
) -> Result<End, Refusal> {
    // Taken before the address is said, so whoever reads it can stop the service at once.
    let mut asked = Asked::to_stop().map_err(failed)?;
    let jobs = app.jobs();
    let (stop, stopped) = oneshot::channel::<()>();
    let serving = anyrig_service::run(listener, app, async {
        let _ = stopped.await;
    });
    tokio::pin!(serving);
    let old = file(program);
    output.answer(ready)?;
    let end = tokio::select! {
        broken = &mut serving => return broken.map(|()| End::Stopped).map_err(failed),
        () = asked.comes() => End::Stopped,
        () = replaced(program, old, &jobs, output) => End::Replaced,
    };
    let left = match end {
        End::Stopped => tokio::select! {
            broken = &mut serving => return broken.map(|()| End::Stopped).map_err(failed),
            left = work_ends(&jobs, &mut asked, output) => left?,
        },
        End::Replaced => Ok(()),
    };
    let _ = stop.send(());
    let end = tokio::select! {
        answered = &mut serving => answered.map(|()| end).map_err(failed),
        () = sleep(LAST_ANSWERS) => Ok(end),
        // Somebody who asks now wants it to end, and at once.
        () = asked.comes() => Ok(End::Stopped),
    };
    left.and(end)
}

/// Waits for what is still at work. The service answers the pages meanwhile, so they see it until it is done.
/// The outer refusal is for somebody who does not want to wait.
async fn work_ends(
    jobs: &Jobs,
    asked: &mut Asked,
    output: Output,
) -> Result<Result<(), Refusal>, Refusal> {
    tokio::select! {
        left = last_jobs(jobs, output) => Ok(left),
        () = asked.comes() => jobs.cut_off().map_or(Ok(Ok(())), Err),
    }
}

/// Done once another file stands where the program was and nothing is at work any more. The new program would
/// cut a start off, and nobody would hear what became of it. A missing file was uninstalled, and the service
/// goes on until it is stopped.
async fn replaced(program: &Path, old: Option<(u64, u64)>, jobs: &Jobs, output: Output) {
    let mut has_said_it = false;
    loop {
        sleep(BETWEEN_LOOKS).await;
        let now = file(program);
        if now.is_none() || now == old {
            continue;
        }
        if jobs.close_when_idle() {
            return;
        }
        if !has_said_it && !output.json {
            output.note("a new version is installed. It takes over once what is at work is done");
        }
        has_said_it = true;
    }
}

/// Which file it is, whatever its name.
fn file(path: &Path) -> Option<(u64, u64)> {
    fs::metadata(path).ok().map(|meta| (meta.dev(), meta.ino()))
}

fn failed(e: io::Error) -> Refusal {
    Refusal::internal(format!("The service stopped: {e}"))
}
