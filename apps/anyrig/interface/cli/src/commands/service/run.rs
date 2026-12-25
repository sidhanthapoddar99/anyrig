//! The process of the background service, and how it comes to be.

use std::{
    env, fs, io,
    os::{
        fd::OwnedFd,
        unix::{fs::MetadataExt, process::CommandExt},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyrig_base::{
    home::{self, Home},
    steps,
};
use anyrig_service::SignIn;
use anyrig_types::cause::{Cause, Refusal};
use anyrig_watch::{Ask, End, Rhythm, Said, Service};
use clap::Args;
use jiff::SignedDuration;

use super::{page::WebPage, tether};
use crate::{
    VERSION,
    commands::{PROVIDERS, serve, update},
    signals::Asked,
};

/// How long a service that runs may take for a word.
const ANSWERS: Duration = Duration::from_millis(500);
/// How long a new service waits for the one before it to end.
const BEFORE_IT: Duration = Duration::from_secs(20);

/// A program for tests looks more often, and goes when the test says.
fn rhythm() -> Rhythm {
    if !anyrig_providers::HAS_FAKE {
        return Rhythm::USUAL;
    }
    let lingers = env::var("ANYRIG_TEST_LINGER").ok();
    let lingers = lingers.and_then(|seconds| seconds.parse().ok());
    let lingers = SignedDuration::from_secs(lingers.unwrap_or(60));
    Rhythm {
        tick: SignedDuration::from_millis(50),
        again: SignedDuration::from_millis(200),
        linger: lingers,
        page: lingers,
        ..Rhythm::USUAL
    }
}

/// What the program tells its own copy.
#[derive(Debug, Default, Args)]
pub(crate) struct Run {
    /// Leave the terminal first, and start the service from there
    #[arg(long)]
    apart: bool,
    /// The port that comes as the standard input
    #[arg(long)]
    port: Option<u16>,
    /// The folder of the web page at that port
    #[arg(long)]
    folder: Option<PathBuf>,
}

/// Whether the one that answers is older than this program.
fn is_older(said: &Said) -> bool {
    let of = |version: &str| version.parse::<semver::Version>().ok();
    of(&said.version) < of(VERSION)
}

/// Makes sure that the service of this home runs, and does not wait until it is ready. An older one ends for
/// this program's own.
pub(crate) fn start(home: &Home) -> Result<(), Refusal> {
    if !tether::holds() {
        return Err(Refusal::new(
            Cause::Unsupported,
            "This anyrig was built for tests, and it starts no service by itself",
            "Use the one that people install",
        ));
    }
    match anyrig_watch::ask(home, &Ask::Hello, ANSWERS) {
        Some(Ok(said)) if is_older(&said) => {
            let _ = anyrig_watch::ask(home, &Ask::Stop, ANSWERS);
        }
        // Another version that does not even know this word runs all the same.
        Some(_) => return Ok(()),
        // It starts, it ends or it hangs. In the first two cases somebody else sees to it.
        None if anyrig_watch::runs(home) => return Ok(()),
        None => {}
    }
    let failed = |e: io::Error| {
        Refusal::internal(format!("The background service could not be started: {e}"))
    };
    // The copy leaves the terminal and starts another one, so that this program is no parent of the service: a
    // service that ended would stay in the list of processes for as long as its parent runs.
    let mut copy = Command::new(update::program()?);
    steps::forget(&mut copy);
    let status = copy
        .args(["service", "run", "--apart"])
        .env(home::VARIABLE, home.root())
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(failed)?;
    if status.success() {
        return Ok(());
    }
    Err(Refusal::internal("The background service did not start"))
}

/// The service itself.
pub(crate) fn run(asked: Run) -> Result<(), Refusal> {
    // Read before anything can replace it. Afterwards the system gives no usable path for this process.
    let program = update::program()?;
    if !tether::holds() {
        return Ok(());
    }
    tether::fasten();
    let home = Home::open()?;
    if asked.apart {
        return apart(&program, &home);
    }
    let Some(place) = place(&home)? else {
        return Ok(());
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| Refusal::internal(format!("The service could not begin: {e}")))?;
    let old = file(&program);
    let path = program.clone();
    let ended = runtime.block_on(async {
        let mut page = WebPage::new(home.clone());
        if let Some(port) = asked.port
            && let (listener, Some(before)) = serve::port_and_sign_in(&home, port)?
        {
            let (sign_in, _) = SignIn::open(Some(before))?;
            page.serve(listener, sign_in, asked.folder)?;
        }
        let service = Service {
            home: home.clone(),
            providers: PROVIDERS,
            version: VERSION.to_owned(),
            rhythm: rhythm(),
            page,
            // A file that is missing was uninstalled, and the service goes on for what is open.
            is_replaced: Box::new(move || file(&path).is_some_and(|now| Some(now) != old)),
        };
        let mut signals = Asked::to_stop()
            .map_err(|e| Refusal::internal(format!("The signals cannot be watched for: {e}")))?;
        service.run(&place, signals.comes()).await
    });
    // A provider that still says nothing does not hold up the end.
    runtime.shutdown_background();
    let (end, page) = ended?;
    if end != End::Replaced {
        return Ok(());
    }
    let mut next = Command::new(&program);
    next.args(["service", "run"]);
    if let Some((listener, port, folder)) = page.leave() {
        next.args(["--port", &port.to_string()]);
        if let Some(folder) = folder {
            next.arg("--folder").arg(folder);
        }
        // The port goes along, so it is free at no moment.
        next.stdin(OwnedFd::from(listener));
    }
    let e = next.exec();
    Err(Refusal::internal(format!(
        "The new version could not be started: {e}"
    )))
}

/// Leaves the terminal, so that closing it does not end the service, and starts the service from there.
fn apart(program: &Path, home: &Home) -> Result<(), Refusal> {
    let failed = |e: io::Error| Refusal::internal(format!("The service cannot be started: {e}"));
    rustix::process::setsid().map_err(|e| failed(e.into()))?;
    let log = anyrig_watch::log_file(home).map_err(failed)?;
    let started = Command::new(program)
        .args(["service", "run"])
        .stderr(log)
        .spawn();
    started.map(drop).map_err(failed)
}

/// Waits until it is the only one, or gives up when another one that is no older answers.
fn place(home: &Home) -> Result<Option<anyrig_watch::Place>, Refusal> {
    let began = Instant::now();
    loop {
        if let Some(place) = anyrig_watch::Place::take(home)? {
            return Ok(Some(place));
        }
        let is_there = anyrig_watch::ask(home, &Ask::Hello, ANSWERS);
        if matches!(&is_there, Some(Ok(said)) if !is_older(said)) || began.elapsed() > BEFORE_IT {
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Which file it is, whatever its name.
fn file(path: &Path) -> Option<(u64, u64)> {
    fs::metadata(path).ok().map(|meta| (meta.dev(), meta.ino()))
}

/// The folder that the person is in.
pub(crate) fn here() -> Option<PathBuf> {
    env::current_dir().ok()
}
