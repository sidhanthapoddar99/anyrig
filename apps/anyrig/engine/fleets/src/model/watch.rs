//! Whether a model answers, how busy it is, and when it ends sooner than its server would.

use anyrig_access::Host;
use anyrig_actions::Engine;
use anyrig_base::{random, steps};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    record::Record,
    server::ServerState,
    words::{clean, span},
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    model::{
        Doors, IDLE_WARNING, MISSES, MOST_RESTARTS, Model, ModelState, Runs, doors, http,
        look::{keep_output, server_of},
        metrics::Numbers,
        server::{self, Reach},
        start::item,
        store,
    },
    unit::{self, Is, Secrets},
};

/// Enough for the last lines of its output.
const LAST: u32 = 4096;

pub(super) async fn look(
    engine: &Engine,
    model: &mut Model,
    doors: &mut Doors,
) -> Result<(), Refusal> {
    let Some(record) = server_of(engine, model)? else {
        return model.ends_because(engine, "Its server has no record any more".to_owned());
    };
    let now = engine.now();
    let end = record.server().and_then(|server| server.proved_end);
    if !record.is_open() || end.is_some_and(|end| end <= now) {
        return model.ends_because(engine, "Its server has ended".to_owned());
    }
    let is_up = record
        .server()
        .is_some_and(|server| server.state == ServerState::Proved);
    if model.state == ModelState::Loading {
        let asked = match is_up {
            true => loading(engine, model, &record, doors).await,
            false => no_work(engine, model),
        };
        in_time(engine, model, asked)
    } else if is_up {
        answering(engine, model, &record, doors).await
    } else {
        no_work(engine, model)
    }
}

fn no_work(engine: &Engine, model: &mut Model) -> Result<(), Refusal> {
    cannot_ask(
        engine,
        model,
        "Its server takes no work now. See it: anyrig ps".to_owned(),
    )
}

/// Ends a model that has not answered in time, whatever this look found. A server that says nothing any more
/// would cost money until its own end.
fn in_time(engine: &Engine, model: &mut Model, asked: Result<(), Refusal>) -> Result<(), Refusal> {
    let ready_within = SignedDuration::from_secs(model.ready_within_seconds);
    let begun = model.begun_at.unwrap_or(model.created_at);
    let is_late = engine.now().duration_since(begun) >= ready_within;
    if model.state != ModelState::Loading || !is_late {
        return asked;
    }
    let last = asked.err().map(|why| format!(". {}", why.message));
    let why = format!(
        "It did not answer {} within {}{}",
        model.health,
        span(ready_within),
        last.unwrap_or_default()
    );
    model.ends_because(engine, why)
}

/// The program runs and has not answered yet, for the first time or after it began again.
async fn loading(
    engine: &Engine,
    model: &mut Model,
    record: &Record,
    doors: &mut Doors,
) -> Result<(), Refusal> {
    let host = engine.host(record);
    let Some(unit) = model.unit.clone() else {
        return model.ends_because(engine, "Its program never began".to_owned());
    };
    let seen = unit::look(&host, &unit).await?;
    match seen.is {
        Is::Running(_) => {}
        Is::Ended | Is::Died => return again(engine, model, record).await,
        Is::NotThere => return begin_again(engine, model, &host, &unit).await,
    }
    pin(model, &host, &unit).await;
    match server::listens(&host, model.port).await? {
        // Asked before the first request ever goes there.
        Some(Reach::Others) => {
            let why = format!(
                "Its port {} was open to other computers, so it was stopped. A model has to listen on 127.0.0.1",
                model.port
            );
            return model.ends_because(engine, why);
        }
        Some(Reach::Itself) => {
            let here = doors.open(engine, &host, model).await;
            if let Ok(here) = here
                && is_well(here, &model.health).await
            {
                answers(model, engine.now());
                steps::reached("model.answers");
                return model.save(engine);
            }
        }
        None => {}
    }
    model.why = last_line(&host, &unit, model).await;
    model.save(engine)
}

/// It answered before.
async fn answering(
    engine: &Engine,
    model: &mut Model,
    record: &Record,
    doors: &mut Doors,
) -> Result<(), Refusal> {
    let host = engine.host(record);
    let here = match doors.open(engine, &host, model).await {
        Ok(here) => here,
        // Nobody can ask it now, and that says nothing about the model. It never counts as quiet either.
        Err(why) => return cannot_ask(engine, model, why.message),
    };
    if is_well(here, &model.health).await {
        answers(model, engine.now());
        numbers(engine, model, here).await?;
        idle(engine, model)?;
        return model.save(engine);
    }
    if !doors::answers(here) {
        return cannot_ask(engine, model, "The way to the model is closed".to_owned());
    }
    model.quiet_since = None;
    model.misses = model.misses.saturating_add(1);
    if let Some(unit) = &model.unit {
        let seen = unit::look(&host, unit).await?;
        if matches!(seen.is, Is::Ended | Is::Died) {
            return again(engine, model, record).await;
        }
    }
    if model.misses >= MISSES {
        model.state = ModelState::Silent;
        model.why = Some(format!(
            "Its program runs, and it did not answer {} {} times in a row",
            model.health, model.misses
        ));
    }
    model.save(engine)
}

fn cannot_ask(engine: &Engine, model: &mut Model, why: String) -> Result<(), Refusal> {
    model.quiet_since = None;
    model.why = Some(why);
    model.save(engine)
}

async fn is_well(here: u16, health: &str) -> bool {
    let answer = http::get(here, health).await;
    answer.is_some_and(|answer| answer.status == 200)
}

fn answers(model: &mut Model, now: Timestamp) {
    model.state = ModelState::Answering;
    model.answered_at = Some(now);
    model.misses = 0;
    model.why = None;
}

/// Asks how busy it is, keeps the numbers, and works out since when it is quiet.
async fn numbers(engine: &Engine, model: &mut Model, here: u16) -> Result<(), Refusal> {
    let Some(path) = model.metrics.clone() else {
        return Ok(());
    };
    let answer = http::get(here, &path).await;
    let answer = answer.filter(|answer| answer.status == 200);
    let numbers = answer.map(|answer| Numbers::read(&answer.body));
    let numbers = numbers.unwrap_or_default();
    store::sample(engine, &model.id, &numbers)?;
    count(model, &numbers, engine.now());
    if model.idle_seconds.is_some()
        && model.quiet_since.is_none()
        && numbers.has_requests().is_none()
    {
        model.why = Some(format!(
            "It does not say how busy it is on {path}, so it stays until its own end"
        ));
    }
    Ok(())
}

/// Adds the new tokens, and moves the beginning of the quiet time.
pub(super) fn count(model: &mut Model, numbers: &Numbers, now: Timestamp) {
    let counter = numbers.tokens().and_then(whole);
    let before = model.counter;
    if let Some(counter) = counter {
        // A lower one than before began again at 0, with the program.
        let more = match before {
            Some(before) if before <= counter => counter - before,
            _ => counter,
        };
        model.tokens = Some(model.tokens.unwrap_or(0).saturating_add(more));
        model.counter = Some(counter);
    }
    model.quiet_since = match (numbers.has_requests(), counter) {
        (Some(false), Some(_)) if counter == before => model.quiet_since.or(Some(now)),
        // Something was asked since the last look, so the quiet time begins now.
        (Some(false), Some(_)) => Some(now),
        // It works, or nobody can tell. Neither is quiet.
        _ => None,
    };
}

/// A count as a whole number. Nothing for one that is none.
fn whole(number: f64) -> Option<u64> {
    // Above this a count of this kind is not exact any more.
    const MOST: f64 = 9_007_199_254_740_992.0;
    if !(0.0..=MOST).contains(&number) {
        return None;
    }
    format!("{number:.0}").parse().ok()
}

/// Ends it when nobody asked it anything for as long as the person said. Only its own server ends this way.
fn idle(engine: &Engine, model: &mut Model) -> Result<(), Refusal> {
    let (Some(idle), Some(since), None) = (model.idle(), model.quiet_since, &model.on) else {
        return Ok(());
    };
    let now = engine.now();
    let mut since = since;
    if now.duration_since(model.changed_at) > IDLE_WARNING {
        // Nobody looked for a while, so nobody was warned. It gets the time of the warning once more.
        let warned = idle.saturating_sub(IDLE_WARNING);
        since = since.max(now.checked_sub(warned).unwrap_or(since));
        model.quiet_since = Some(since);
    }
    if now.duration_since(since) >= idle {
        return model.ends_because(
            engine,
            format!("Nobody asked it anything in {}", span(idle)),
        );
    }
    Ok(())
}

/// Its program has ended. One that answered before is started again on the same server, a few times. One that
/// never answered would end the same way again, so its server ends at once.
async fn again(engine: &Engine, model: &mut Model, record: &Record) -> Result<(), Refusal> {
    keep_output(engine, model, record).await;
    let host = engine.host(record);
    let Some(old) = model.unit.clone() else {
        return model.ends_because(engine, "Its program never began".to_owned());
    };
    let last = last_line(&host, &old, model).await;
    let last = last.map(|line| format!(". The last it said: {line}"));
    let last = last.unwrap_or_default();
    if model.answered_at.is_none() {
        let why = format!("Its program ended before it answered{last}");
        return model.ends_because(engine, why);
    }
    if model.restarts >= MOST_RESTARTS {
        let why =
            format!("Its program was started again {MOST_RESTARTS} times and ended again{last}");
        return model.ends_because(engine, why);
    }
    if let Some(docker) = model.docker {
        // It holds the port and the GPU when only the program that waited for it has died.
        server::remove(&host, &Model::container(&old), docker).await?;
    }
    let unit = random::record_id(engine.now())?;
    model.unit = Some(unit.clone());
    model.restarts += 1;
    model.misses = 0;
    model.quiet_since = None;
    model.state = ModelState::Loading;
    model.begun_at = Some(engine.now());
    model.why = Some(format!("Its program ended, and it is started again{last}"));
    model.save(engine)?;
    begin_again(engine, model, &host, &unit).await
}

/// Begins the program on a server that has its secrets already.
async fn begin_again(
    engine: &Engine,
    model: &mut Model,
    host: &Host<'_>,
    unit: &RecordId,
) -> Result<(), Refusal> {
    let Some(first) = model.first_unit.clone().filter(|first| first != unit) else {
        // The first one never arrived there, and its secrets with it.
        return model.ends_because(engine, "Its program never began".to_owned());
    };
    let secrets = if model.secrets.is_empty() {
        Secrets::None
    } else {
        Secrets::Of(&first)
    };
    unit::begin(host, unit, None, &[item(model, unit)], secrets).await?;
    model.save(engine)
}

/// Writes down which image runs exactly, once that is known.
async fn pin(model: &mut Model, host: &Host<'_>, unit: &RecordId) {
    let Some(docker) = model.docker else {
        return;
    };
    if let Runs::Image { digest, .. } = &mut model.runs
        && digest.is_none()
    {
        *digest = server::digest(host, &Model::container(unit), docker).await;
    }
}

/// The last line that its program printed, without anything that a terminal would act on.
async fn last_line(host: &Host<'_>, unit: &RecordId, model: &Model) -> Option<String> {
    let text = unit::said(host, unit, 1, LAST, &model.secrets).await.ok()?;
    let line = text.lines().rev().find(|line| !line.trim().is_empty())?;
    let line: String = clean(line.trim()).chars().take(300).collect();
    Some(line)
}
