//! Whether a model answers, how busy it is, and when it ends sooner than its server would.

use anyrig_access::{Host, Reach};
use anyrig_actions::Engine;
use anyrig_base::{random, steps, stop::Asked};
use anyrig_jobs::{Job, JobState, Jobs, Tending};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    server::ServerState,
    words::span,
};
use jiff::{SignedDuration, Timestamp};

use crate::model::{
    Door, IDLE_WARNING, MISSES, MOST_RESTARTS, Model, ModelState, Runs, door, http,
    look::server_of, metrics::Numbers, start::serve, store,
};

pub(super) async fn look(
    engine: &Engine,
    model: &mut Model,
    door: &mut Door,
    asked: &Asked,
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
        let loaded = match is_up {
            true => loading(engine, model, &record, door, asked).await,
            false => no_work(engine, model),
        };
        in_time(engine, model, loaded)
    } else if is_up {
        answering(engine, model, &record, door, asked).await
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
fn in_time(engine: &Engine, model: &mut Model, loaded: Result<(), Refusal>) -> Result<(), Refusal> {
    let ready_within = SignedDuration::from_secs(model.ready_within_seconds);
    let begun = model.begun_at.unwrap_or(model.created_at);
    let is_late = engine.now().duration_since(begun) >= ready_within;
    if model.state != ModelState::Loading || !is_late {
        return loaded;
    }
    let last = loaded.err().map(|why| format!(". {}", why.message));
    let why = format!(
        "It did not answer {} within {}{}",
        model.health,
        span(ready_within),
        last.unwrap_or_default()
    );
    model.ends_because(engine, why)
}

/// How its job stands, by the server's word of now. Nothing when that never began, because the program that wrote it
/// down stopped before that.
async fn job_of(engine: &Engine, model: &Model, asked: &Asked) -> Result<Option<Job>, Refusal> {
    let Some(id) = &model.job else {
        return Ok(None);
    };
    match Jobs::of(engine).tend(id, Tending::default(), asked).await {
        Ok(job) if !job.state.is_over() && job.problem.is_some() => {
            let why = job.problem;
            Err(why.unwrap_or_else(|| Refusal::internal("A problem is gone")))
        }
        Ok(job) => Ok(Some(job)),
        Err(why) if why.cause == Cause::NotFound => Ok(None),
        Err(why) => Err(why),
    }
}

/// The program runs and has not answered yet, for the first time or after it began again.
async fn loading(
    engine: &Engine,
    model: &mut Model,
    record: &Record,
    door: &mut Door,
    asked: &Asked,
) -> Result<(), Refusal> {
    let host = engine.host(record);
    let Some(job) = job_of(engine, model, asked).await? else {
        return serve(engine, model, record).await;
    };
    if job.state.is_over() {
        return again(engine, model, record, &job).await;
    }
    pin(model, &host).await;
    match host.listens(model.port).await? {
        // Asked before the first request ever goes there.
        Some(Reach::Others) => {
            let why = format!(
                "Its port {} was open to other computers, so it was stopped. A model has to listen on 127.0.0.1",
                model.port
            );
            return model.ends_because(engine, why);
        }
        Some(Reach::Itself) => {
            let here = door.open(engine, &host, model, asked).await;
            if let Ok(here) = here
                && is_well(here, &model.health).await
            {
                answers(model, engine.now());
                model.save(engine)?;
                steps::reached("model.answers");
                return Ok(());
            }
        }
        None => {}
    }
    model.why = Some(job.last_line).filter(|line| !line.is_empty());
    model.save(engine)
}

/// It answered before.
async fn answering(
    engine: &Engine,
    model: &mut Model,
    record: &Record,
    door: &mut Door,
    asked: &Asked,
) -> Result<(), Refusal> {
    let host = engine.host(record);
    let here = match door.open(engine, &host, model, asked).await {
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
    if !door::answers(here) {
        return cannot_ask(engine, model, "The way to the model is closed".to_owned());
    }
    model.quiet_since = None;
    model.misses = model.misses.saturating_add(1);
    let job = match job_of(engine, model, asked).await {
        Ok(job) => job,
        Err(why) => return cannot_ask(engine, model, why.message),
    };
    if let Some(job) = job.filter(|job| job.state.is_over()) {
        return again(engine, model, record, &job).await;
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
async fn again(
    engine: &Engine,
    model: &mut Model,
    record: &Record,
    job: &Job,
) -> Result<(), Refusal> {
    let last = match (job.last_line.as_str(), &job.why) {
        ("", None) => String::new(),
        ("", Some(why)) => format!(". {why}"),
        (line, _) => format!(". The last it said: {line}"),
    };
    if job.state == JobState::Stopped {
        // A person stopped it, and nothing works against that.
        return model.ends_because(engine, "Somebody stopped its program".to_owned());
    }
    if model.answered_at.is_none() {
        let why = format!("Its program ended before it answered{last}");
        return model.ends_because(engine, why);
    }
    if model.restarts >= MOST_RESTARTS {
        let why =
            format!("Its program was started again {MOST_RESTARTS} times and ended again{last}");
        return model.ends_because(engine, why);
    }
    model.job = Some(random::record_id(engine.now())?);
    model.restarts += 1;
    model.misses = 0;
    model.quiet_since = None;
    model.state = ModelState::Loading;
    model.begun_at = Some(engine.now());
    model.why = Some(format!("Its program ended, and it is started again{last}"));
    model.save(engine)?;
    steps::reached("model.again");
    // The server has its secrets already.
    serve(engine, model, record).await
}

/// Writes down which image runs exactly, once that is known.
async fn pin(model: &mut Model, host: &Host<'_>) {
    let Some(docker) = model.docker else {
        return;
    };
    if let Runs::Image { digest, .. } = &mut model.runs
        && digest.is_none()
    {
        *digest = host.image_of(&model.id, docker).await;
    }
}
