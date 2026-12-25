//! What the commands for fleets, pools and models share: a start that goes on after its command is over, and a wait that
//! only looks.

use std::{future::Future, sync::Arc, time::Duration};

use anyrig_actions::{Engine, project::is_as_seen, start::STOPPING};
use anyrig_base::stop::Asked;
use anyrig_fleets::Looked;
use anyrig_types::cause::{Cause, Refusal};
use tokio::time::{Instant, sleep};

use crate::{
    ask::Consent,
    commands,
    output::Output,
    renting::{Kind, Renting},
    signals,
};

/// How often a command that waits compares the records with what the providers say. A look at a job asks its provider
/// itself once the job's server is silent.
const SETTLE: Duration = Duration::from_secs(60);

/// The first servers, by the one choice and the one look that every start takes. Where one is meant to follow, what an
/// earlier anyrig had left halfway is settled first.
pub(crate) async fn first_servers(
    renting: &Renting,
    kind: &Kind,
    is_start: bool,
    output: Output,
) -> Result<Looked, Refusal> {
    let engine = &renting.engine;
    if is_start {
        for one in engine.look_first(engine.login(&renting.account)).await? {
            if !output.json {
                output.note(&one.text());
            }
        }
    }
    let plan = renting.plan().await?;
    Looked::of(
        engine,
        &renting.request,
        renting.how,
        (renting.wish.as_ref(), kind.names_an_account()),
        (renting.chosen.as_ref(), plan),
    )
}

/// Shows a person what they would agree to, and asks. A program has agreed by asking.
pub(crate) fn agrees(
    engine: &Engine,
    consent: Consent,
    output: Output,
    (text, question): (&str, &str),
) -> Result<(), Refusal> {
    if output.json {
        return Ok(());
    }
    output.print(text);
    consent.ask(question, "nothing was started")?;
    // The answer may have taken a while, and it was about the file that was in force then.
    let now = commands::config(&engine.home)?.project;
    is_as_seen(now.as_ref(), engine.config.project.as_ref())
}

/// The first Ctrl+C lets what is being started end in order. The second one ends the program where it stands.
pub(crate) fn stops_twice(output: Output, cut_off: Refusal) -> Result<Arc<Asked>, Refusal> {
    let asked = Arc::new(Asked::default());
    let told = asked.clone();
    signals::watch(output, move || {
        if told.ask() > 1 {
            return Some(cut_off.clone());
        }
        if !output.json {
            output.note(STOPPING);
        }
        None
    })?;
    Ok(asked)
}

/// Settles what is open, and not more often than needed.
#[derive(Default)]
pub(crate) struct Settles(Option<Instant>);

impl Settles {
    pub(crate) async fn when_due(&mut self, engine: &Engine, output: Output) {
        if self.0.is_some_and(|last| last.elapsed() < SETTLE) {
            return;
        }
        self.0 = Some(Instant::now());
        // The records still say what is known, and the next look asks again.
        if let Err(why) = engine.settle(&[]).await
            && !output.json
        {
            output.note(&why.message);
        }
    }
}

/// Waits for this long, or until somebody asks to stop.
pub(crate) async fn pause(time: Duration, asked: &Asked) {
    tokio::select! {
        () = sleep(time) => {}
        () = asked.reaches(1) => {}
    }
}

/// Looks until it is gone. `look` gives whether a look happened, and nothing where another program was at one, and then
/// what is still not gone. After three looks that all left something it says so.
pub(crate) async fn until_gone<F: Future<Output = Result<(bool, Option<String>), Refusal>>>(
    what: &str,
    again: &str,
    mut look: impl FnMut() -> F,
) -> Result<(), Refusal> {
    let mut looks = 0;
    loop {
        let (has_looked, left) = look().await?;
        let Some(left) = left else {
            return Ok(());
        };
        looks += u32::from(has_looked);
        if looks >= 3 {
            return Err(Refusal::new(
                Cause::CannotTell,
                format!("{what} is not gone yet. {left}"),
                format!("Ask again: {again}"),
            ));
        }
        sleep(Duration::from_secs(if has_looked { 5 } else { 1 })).await;
    }
}
