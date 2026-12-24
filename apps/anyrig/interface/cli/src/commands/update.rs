use std::{env, path::PathBuf};

use anyrig_base::{files, home::Home, lock::Lock};
use anyrig_types::cause::{Cause, Refusal};
use anyrig_update::{Error, Outcome, Progress, Source, State};
use schemars::JsonSchema;
use semver::Version;
use serde::Serialize;

use crate::{
    VERSION,
    output::{Answer, Output},
};

/// What an update did.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Updated {
    /// The version installed now.
    pub(crate) version: String,
    /// The version it was, when it changed.
    pub(crate) from: Option<String>,
    /// Whether anyrig stays at this version until it is unpinned.
    pub(crate) pinned: bool,
}

impl Answer for Updated {
    fn text(&self) -> String {
        let done = match (&self.from, self.pinned) {
            (Some(from), _) => format!("anyrig is now {}. It was {from}", self.version),
            (None, true) => format!("anyrig is {}", self.version),
            (None, false) => format!("anyrig {} is the newest", self.version),
        };
        if self.pinned {
            return format!(
                "{done}\nIt stays at this version until you run: anyrig update --unpin"
            );
        }
        done
    }
}

/// It never opens the database, so an update still works when only a newer anyrig can read it.
pub(crate) fn run(pin: Option<&str>, unpin: bool, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let _lock = Lock::take_or_refuse(&home.lock("update"), "updating anyrig")?;
    let mut state = read(&home)?;
    if unpin && state.pinned.take().is_some() {
        write(&home, &state)?;
    }
    if let Some(version) = pin {
        state.pinned = Some(anyrig_update::version(version).map_err(refusal)?);
    }
    let progress = if output.has_a_reader() {
        Progress::Bar
    } else {
        Progress::Quiet
    };
    let outcome = anyrig_update::update(
        &Source::of_this_process(),
        &state,
        &current()?,
        &program()?,
        progress,
    )
    .map_err(refusal)?;
    // Only now, so a version that does not exist is never pinned.
    if pin.is_some() {
        write(&home, &state)?;
    }
    let (version, from) = match outcome {
        Outcome::Updated { from, to } => (to.to_string(), Some(from.to_string())),
        Outcome::Newest | Outcome::Pinned => (VERSION.to_owned(), None),
    };
    output.answer(&Updated {
        version,
        from,
        pinned: state.pinned.is_some(),
    })
}

pub(crate) fn current() -> Result<Version, Refusal> {
    VERSION
        .parse()
        .map_err(|_| Refusal::internal(format!("This anyrig has no real version: {VERSION}")))
}

/// The file this process was started from.
pub(crate) fn program() -> Result<PathBuf, Refusal> {
    env::current_exe()
        .map_err(|e| Refusal::internal(format!("anyrig cannot find its own file: {e}")))
}

/// A file that cannot be understood is an error and not an empty state, because it may hold a pin.
pub(crate) fn read(home: &Home) -> Result<State, Refusal> {
    let path = home.update_state();
    let Some(bytes) = files::read_private(&path)? else {
        return Ok(State::default());
    };
    serde_json::from_slice(&bytes).map_err(|_| {
        Refusal::new(
            Cause::Home,
            format!("{} is damaged", path.display()),
            format!(
                "Delete it, and pin the version again if one was pinned: rm {}",
                path.display()
            ),
        )
    })
}

pub(crate) fn write(home: &Home, state: &State) -> Result<(), Refusal> {
    let bytes = serde_json::to_vec(state)
        .map_err(|e| Refusal::internal(format!("The update state: {e}")))?;
    files::write_private(&home.update_state(), &bytes)
}

pub(crate) fn refusal(error: Error) -> Refusal {
    let (cause, fix) = match &error {
        Error::NotAVersion(_) => (
            Cause::Usage,
            "Write it as three numbers: anyrig update --pin 0.1.0",
        ),
        Error::NoRelease(_) => (
            Cause::Update,
            "See what there is: https://github.com/sidhanthapoddar99/anyrig/releases",
        ),
        Error::Unreadable { .. } => (Cause::Update, "Check the network, then try again"),
        Error::Mismatch(_) => (Cause::Update, "Try again. If it stays, report it"),
        Error::NotPlaced(_) => (
            Cause::Update,
            "Check who owns the program and its folder. Nothing was changed",
        ),
    };
    Refusal::new(cause, error.to_string(), fix)
}
