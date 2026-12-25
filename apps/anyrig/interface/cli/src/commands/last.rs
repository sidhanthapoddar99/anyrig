//! The end of a program that still has work which a page or a screen asked for.

use std::{io, time::Duration};

use anyrig_actions::{
    jobs::{Job, Jobs},
    start::STOPPING,
};
use anyrig_types::cause::{Cause, Refusal};
use tokio::time::sleep;

use crate::{output::Output, signals::Asked};

/// How often it looks whether the work is done.
const BETWEEN_ASKS: Duration = Duration::from_millis(50);

/// Tells every start to stop, and is done once nothing is at work any more. It says what came of each. A
/// server that may still cost money makes the end of the program a refusal, so nobody misses it.
pub(crate) async fn last_jobs(jobs: &Jobs, output: Output) -> Result<(), Refusal> {
    let say = |text: &str| {
        if !output.json {
            output.note(text);
        }
    };
    let waits = jobs.close();
    if waits.is_empty() {
        return Ok(());
    }
    for job in &waits {
        say(&format!("this is still at work: {}", named(job)));
    }
    say(STOPPING);
    while jobs.is_at_work() {
        sleep(BETWEEN_ASKS).await;
    }
    let mut left = Ok(());
    let is_one = |job: &Job| waits.iter().any(|one| one.key == job.key);
    for job in jobs.list().into_iter().filter(is_one) {
        match job.failure {
            None => say(&job.says.unwrap_or(job.title)),
            Some(why) => {
                say(&format!("{}. {}", job.title, why.left.says));
                if !why.left.may_run.is_empty() && why.refusal.cause != Cause::Stopped {
                    left = Err(why.refusal);
                }
            }
        }
    }
    left
}

/// Such as "Starting demo (rec_…)".
pub(super) fn named(job: &Job) -> String {
    match job.servers.as_slice() {
        [one] => format!("{} ({one})", job.title),
        _ => job.title.clone(),
    }
}

/// The same for a program that has no loop of its own. A signal meanwhile ends it at once.
pub(crate) fn wait(jobs: &Jobs, output: Output) -> Result<(), Refusal> {
    if !jobs.is_at_work() {
        return Ok(());
    }
    let failed = |e: io::Error| Refusal::internal(format!("The end cannot be waited for: {e}"));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(failed)?;
    runtime.block_on(async {
        let mut asked = Asked::to_stop().map_err(failed)?;
        tokio::select! {
            done = last_jobs(jobs, output) => done,
            () = asked.comes() => jobs.cut_off().map_or(Ok(()), Err),
        }
    })
}
