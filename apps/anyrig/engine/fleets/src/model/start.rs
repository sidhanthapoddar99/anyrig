//! The start of a model: its server, a look at what that server can do, and its program.

use anyrig_access::{serves, serves_image};
use anyrig_actions::Engine;
use anyrig_base::{lock::Lock, random, steps, stop::Asked};
use anyrig_jobs::{Begin, Jobs, PartOf};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
};

use crate::{
    agreed::Order,
    model::{
        Model, ModelState, Rents, Runs,
        look::{finish, server_of},
        plan::{Plan, begin},
    },
};

/// Does what the person agreed to, and comes back once the program of the model runs. Whatever goes wrong before
/// that ends the server that was started for it.
///
/// The lock is held from before the record stands, because another program that finds a start without anybody at
/// work on it ends it.
pub async fn start(engine: &Engine, plan: &Plan, asked: &Asked) -> Result<Model, Refusal> {
    let lock = engine.home.lock(plan.model.id.as_str());
    let _lock = Lock::take_or_refuse(&lock, "starting this model")?;
    let (mut model, secrets) = begin(engine, plan)?;
    let went = go(engine, &mut model, &secrets, asked).await;
    if let Err(why) = went {
        model.ends_because(engine, why.message.clone())?;
        finish(engine, &mut model).await?;
        if model.state != ModelState::Gone {
            let left = model.not_ended.clone().unwrap_or_default();
            return Err(Refusal::new(
                Cause::CannotTell,
                format!(
                    "{}. Its server may still cost money: {left}",
                    why.message.trim_end_matches('.')
                ),
                format!("End it: anyrig models end {}", model.id),
            ));
        }
        return Err(why);
    }
    Ok(model)
}

async fn go(
    engine: &Engine,
    model: &mut Model,
    secrets: &[(String, String)],
    asked: &Asked,
) -> Result<(), Refusal> {
    if let Some(rents) = model.rents.clone() {
        rent(engine, model, &rents, asked).await?;
        steps::reached("model.rented");
    }
    let record = server_of(engine, model)?;
    let record = record.ok_or_else(|| {
        Refusal::new(
            Cause::NotFound,
            "The server for the model is not there any more",
            "See all of them: anyrig ps",
        )
    })?;
    let host = engine.host(&record);
    let with_image = matches!(model.runs, Runs::Image { .. });
    model.docker = host.can_serve(model.port, with_image).await?;
    if asked.times() > 0 {
        return Err(Refusal::new(
            Cause::Stopped,
            "It was told to stop",
            "Start it again",
        ));
    }
    if !secrets.is_empty() {
        host.give_secrets(&model.id, secrets).await?;
    }
    // Written down before it begins, so that a crash never leaves a container that nobody knows.
    model.job = Some(random::record_id(engine.now())?);
    model.save(engine)?;
    serve(engine, model, &record).await?;
    steps::reached("model.begun");
    model.state = ModelState::Loading;
    model.begun_at = Some(engine.now());
    model.save(engine)
}

/// Leaves its program running on the server under the job that the model names. Asked twice, it begins once.
pub(super) async fn serve(engine: &Engine, model: &Model, record: &Record) -> Result<(), Refusal> {
    let served = match (&model.runs, model.docker) {
        (Runs::Command { words }, _) => serves(&model.id, words),
        (
            Runs::Image {
                name,
                digest,
                words,
            },
            Some(docker),
        ) => {
            let image = digest.as_ref().unwrap_or(name);
            serves_image(&model.id, docker, model.port, (image, words))
        }
        (Runs::Image { .. }, None) => {
            return Err(Refusal::internal("An image has no way to Docker"));
        }
    };
    let mut command = vec![
        "env".into(),
        format!("ANYRIG_MODEL={}", model.name).into(),
        // So that a command can say the port without repeating it.
        format!("ANYRIG_PORT={}", model.port).into(),
    ];
    command.extend(served);
    let wanted = Begin {
        id: model.job.clone(),
        name: Some(format!("model {}", model.name)),
        command,
        part_of: Some(PartOf {
            kind: "model".to_owned(),
            id: model.id.to_string(),
        }),
        ..Begin::default()
    };
    match Jobs::of(engine).begin(record, &wanted).await {
        // It may run, and the next look finds that out.
        Err(why) if !Jobs::may_run(&why) => Err(why),
        _ => Ok(()),
    }
}

async fn rent(engine: &Engine, model: &Model, rents: &Rents, asked: &Asked) -> Result<(), Refusal> {
    let what = format!("model {}", model.name);
    let mut agreed = rents.agreed.clone();
    let label = agreed.labels.entry("model".to_owned());
    label.or_insert_with(|| model.name.clone());
    let order = Order {
        what: &what,
        stop: format!("anyrig models end {}", model.id),
        name: &model.name,
        key: model.server_key(),
        time: rents.time,
        // What the person saw. A price that rose since then is refused.
        max_usd: Some(rents.most),
        size: None,
        place: None,
        shared: None,
        there: Some((rents.first.clone(), rents.reason.clone())),
        but: &[],
    };
    let started = agreed.start(engine, order, asked).await;
    started.map(drop).map_err(|not_up| not_up.why)
}
