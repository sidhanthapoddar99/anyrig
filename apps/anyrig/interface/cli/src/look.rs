//! Telling a person about a newer release, at most one look a day.

use std::{
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    time::SystemTime,
};

use anyrig_base::{home::Home, lock::Lock};
use anyrig_config::Config;
use anyrig_types::cause::Refusal;
use anyrig_update::Source;

use crate::{commands::update, output::Output};

/// Says what the last look found, and starts the next one when it is due. The look is a program of its
/// own, so the command never waits for the network. Nothing here is worth an error to a person.
pub(crate) fn after_a_command(output: Output) {
    if output.has_a_reader() {
        let _ = tell(output);
    }
}

fn tell(output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    if !Config::read(&home.config(), anyrig_providers::NAMES)?
        .update
        .look
    {
        return Ok(());
    }
    let state = update::read(&home)?;
    if let Some(newer) = state.newer_than(&update::current()?) {
        output.note(&format!(
            "version {newer} is out. Get it with: anyrig update"
        ));
    }
    if state.look_is_due(SystemTime::now()) {
        let quiet = Stdio::null;
        let look = Command::new(update::program()?)
            .arg("look")
            // A group of its own, so that it does not end with the terminal.
            .process_group(0)
            .stdin(quiet())
            .stdout(quiet())
            .stderr(quiet())
            .spawn();
        drop(look);
    }
    Ok(())
}

/// The look itself.
pub(crate) fn now() -> Result<(), Refusal> {
    let home = Home::open()?;
    // An update, or another look, is at work, and it will know more.
    let Some(_lock) = Lock::try_take(&home.lock("update"))? else {
        return Ok(());
    };
    let mut state = update::read(&home)?;
    if state.look_is_due(SystemTime::now()) {
        state.looked(
            SystemTime::now(),
            anyrig_update::look(&Source::of_this_process())
                .ok()
                .flatten(),
        );
        update::write(&home, &state)?;
    }
    Ok(())
}
