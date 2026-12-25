use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::mpsc::channel,
};

use anyrig_actions::jobs::Jobs;
use anyrig_config::Place;
use anyrig_types::cause::Refusal;

use crate::{
    commands::{PROVIDERS, WAYS},
    output::Output,
};

pub(crate) fn run(page: &str, output: Output) -> Result<(), Refusal> {
    let inventory = super::inventory()?;
    let (tell, changed) = channel();
    let jobs = Jobs::new(
        PROVIDERS,
        inventory.home().clone(),
        Place::here().ok(),
        move || {
            let _ = tell.send(());
        },
    );
    let own = jobs.clone();
    let shown = AssertUnwindSafe(|| anyrig_tui::run(inventory, own, WAYS, changed, page));
    let ended = catch_unwind(shown).unwrap_or_else(|_| {
        // The panic has said what happened.
        Err(Refusal::internal("The terminal UI broke off"))
    });
    // The screen is gone, however it ended. What it began is not left alone.
    super::last::wait(&jobs, output).and(ended)
}
