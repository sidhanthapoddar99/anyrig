//! `anyrig service`: whether the background service runs, and starting and stopping it.

mod page;
mod run;
mod tether;

use std::{
    fmt::Write,
    thread,
    time::{Duration, Instant},
};

use anyrig_actions::Engine;
use anyrig_base::home::Home;
use anyrig_inventory::view::{ServiceView, WorkView};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::{Times, clean, span},
};
use anyrig_watch::{Ask, State};
use clap::Subcommand;
use jiff::Timestamp;

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output},
    table::table,
};

pub(crate) use run::{here, start};

/// How long a service may take to come up or to answer.
const COMES_UP: Duration = Duration::from_secs(10);
/// The same for its end. A server that a page was starting is ended first.
const ENDS: Duration = Duration::from_mins(10);
const BETWEEN_LOOKS: Duration = Duration::from_millis(50);

#[derive(Debug, Subcommand)]
pub(crate) enum ServiceCommand {
    /// Start it, or have it look at every open server now
    Start,
    /// Stop it. Every server still ends by itself
    Stop,
    /// The service itself
    #[command(hide = true)]
    Run(run::Run),
}

pub(crate) fn run(command: Option<ServiceCommand>, output: Output) -> Result<(), Refusal> {
    match command {
        None => {}
        Some(ServiceCommand::Run(asked)) => return run::run(asked),
        Some(ServiceCommand::Start) => {
            reach(&Home::open()?, &Ask::Look)?;
        }
        Some(ServiceCommand::Stop) => stop(&Home::open()?, output)?,
    }
    let home = Home::open()?;
    let engine = Engine::to_look(PROVIDERS, home.clone());
    let (now, times) = match &engine {
        Ok(engine) => (engine.now(), Some(engine.times())),
        // A damaged database says nothing about the service.
        Err(_) => (Timestamp::now(), None),
    };
    output.answer(&Shown {
        view: view(&home),
        now,
        times,
    })
}

/// Asks the service, and starts it first when it does not run. A start or an end that is under way is waited for.
pub(crate) fn reach(home: &Home, ask: &Ask) -> Result<anyrig_watch::Said, Refusal> {
    let began = Instant::now();
    loop {
        // Each time, because the one that was there may just have ended.
        start(home)?;
        if let Some(said) = anyrig_watch::ask(home, ask, COMES_UP) {
            return said;
        }
        if began.elapsed() > COMES_UP {
            return Err(Refusal::new(
                Cause::Internal,
                "The background service does not answer",
                format!(
                    "See what it says: {}. No server depends on it",
                    home.service_log().display()
                ),
            ));
        }
        thread::sleep(BETWEEN_LOOKS);
    }
}

/// Stops the service, and returns once it is gone. It is no error when none runs.
pub(crate) fn stop(home: &Home, output: Output) -> Result<(), Refusal> {
    let began = Instant::now();
    let mut has_said_it = false;
    while anyrig_watch::runs(home) {
        // Asked again, because one that was just starting did not hear it.
        let said = anyrig_watch::ask(home, &Ask::Stop, COMES_UP);
        if let Some(Ok(said)) = said
            && !said.waits.is_empty()
            && !has_said_it
        {
            output.note(&format!(
                "it finishes this first: {}",
                said.waits.join(", ")
            ));
            has_said_it = true;
        }
        if began.elapsed() > if has_said_it { ENDS } else { COMES_UP * 2 } {
            let process = State::read(home).map(|state| state.process);
            let process = process.map_or_else(String::new, |id| format!(": kill {id}"));
            return Err(Refusal::new(
                Cause::Busy,
                "The background service does not stop",
                format!("End its process. No server depends on it{process}"),
            ));
        }
        thread::sleep(BETWEEN_LOOKS);
    }
    Ok(())
}

/// How the service of this home stands, for every face.
pub(crate) fn view(home: &Home) -> ServiceView {
    let runs = anyrig_watch::runs(home);
    let log = home.service_log().display().to_string();
    let Some(state) = State::read(home) else {
        let says = if runs {
            "It is starting"
        } else {
            "It has not run here yet. It starts by itself with the first server"
        };
        return ServiceView {
            runs,
            says: says.to_owned(),
            log,
            ..ServiceView::default()
        };
    };
    let says = match (&state.ended, runs) {
        (None, true) => "It runs".to_owned(),
        // The one before it has ended, and the new one has not said a word yet.
        (Some(_), true) => "It is starting".to_owned(),
        (Some(ended), false) => ended.says.clone(),
        (None, false) => {
            "It does not run. It was killed, or this computer was restarted".to_owned()
        }
    };
    let work = state.work.into_iter().map(|work| WorkView {
        title: work.what.title().to_owned(),
        last: work.last,
        next: work.next.filter(|_| runs),
        says: work.says,
        is_well: work.is_well,
    });
    ServiceView {
        runs,
        says,
        note: None,
        process: runs.then_some(state.process),
        version: Some(state.version),
        started_at: Some(state.started_at),
        ended_at: state.ended.map(|ended| ended.at),
        page: state.page.filter(|_| runs),
        log,
        work: work.collect(),
    }
}

struct Shown {
    view: ServiceView,
    now: Timestamp,
    times: Option<Times>,
}

impl serde::Serialize for Shown {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.view.serialize(serializer)
    }
}

impl Answer for Shown {
    fn text(&self) -> String {
        let view = &self.view;
        let ago = |at: Timestamp| match self.now.duration_since(at) {
            time if time.as_secs() < 1 => "just now".to_owned(),
            time => format!("{} ago", span(time)),
        };
        let mut text = format!("{}\n", view.says);
        if let (true, Some(process), Some(started)) = (view.runs, view.process, view.started_at) {
            let version = view.version.as_deref().unwrap_or("?");
            let _ = writeln!(
                text,
                "Process {process}, version {version}, started {}",
                ago(started)
            );
        }
        if let (false, Some(ended)) = (view.runs, view.ended_at) {
            let when = self.times.as_ref().map(|times| times.whole(ended));
            let _ = writeln!(text, "It ended {}", when.unwrap_or_else(|| ago(ended)));
        }
        if let Some(page) = &view.page {
            let _ = writeln!(text, "The web page is open at {page}");
        }
        if view.runs && !view.work.is_empty() {
            let columns = [
                ("Work", false),
                ("Last done", false),
                ("Next", false),
                ("Result", false),
            ];
            let rows = view.work.iter().map(|work| {
                let next = work.next.map(|at| match at.duration_since(self.now) {
                    time if time.is_positive() => format!("in {}", span(time)),
                    _ => "now".to_owned(),
                });
                [
                    work.title.clone(),
                    work.last.map_or_else(|| "-".to_owned(), ago),
                    next.unwrap_or_else(|| "-".to_owned()),
                    clean(&work.says),
                ]
            });
            text += &format!("\n{}", table(columns, &rows.collect::<Vec<_>>()));
        }
        text += "\nEvery server ends by itself, whether the service runs or not.\n";
        let _ = writeln!(text, "What it did: {}", view.log);
        text
    }
}
