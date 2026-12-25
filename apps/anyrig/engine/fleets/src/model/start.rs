//! The start of a model: its server, a look at what that server can do, and its program.

use anyrig_actions::Engine;
use anyrig_base::{lock::Lock, random, steps};
use anyrig_lifecycle::Request;
use anyrig_store::Records;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};

use crate::{
    many::{self, Order, Stops, config_of},
    model::{
        Model, ModelState, Rents, Runs,
        look::finish,
        plan::{Plan, begin},
        server,
    },
    unit::{self, Item, Secrets, secret_lines},
};

/// Does what the person agreed to, and comes back once the program of the model runs. Whatever goes wrong before
/// that ends the server that was started for it.
///
/// The lock is held from before the record stands, because another program that finds a start without anybody at
/// work on it ends it.
pub async fn start(engine: &Engine, plan: &Plan, stops: &Stops) -> Result<Model, Refusal> {
    let lock = engine.home.lock(plan.model.id.as_str());
    let _lock = Lock::take_or_refuse(&lock, "starting this model")?;
    let (mut model, secrets) = begin(engine, plan)?;
    let went = go(engine, &mut model, &secrets, stops).await;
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
    stops: &Stops,
) -> Result<(), Refusal> {
    let record = match (&model.on, model.rents.clone()) {
        (Some(on), _) => on_record(&engine.store.list(false)?, on)?,
        (None, Some(rents)) => rent(engine, model, &rents, stops).await?,
        (None, None) => return Err(Refusal::internal("A model has no server and rents none")),
    };
    let host = engine.host(&record);
    model.docker = server::check(&host, model).await?;
    if stops.is_asked() {
        return Err(stopped());
    }
    // Written down before it begins, so that a crash never leaves a container that nobody knows.
    let unit = random::record_id(engine.now())?;
    model.unit = Some(unit.clone());
    model.first_unit = Some(unit.clone());
    model.save(engine)?;
    let lines = secret_lines(secrets);
    let secrets = match secrets {
        [] => Secrets::None,
        _ => Secrets::Lines(&lines),
    };
    unit::begin(&host, &unit, None, &[item(model, &unit)], secrets).await?;
    steps::reached("model.begun");
    model.state = ModelState::Loading;
    model.begun_at = Some(engine.now());
    model.save(engine)
}

fn stopped() -> Refusal {
    Refusal::new(Cause::Stopped, "It was told to stop", "Start it again")
}

/// The one command of the unit.
pub(super) fn item(model: &Model, unit: &RecordId) -> Item {
    let mut vars = vec![("ANYRIG_MODEL".to_owned(), model.name.clone())];
    if matches!(model.runs, Runs::Command { .. }) {
        // So that a command can say the port without repeating it.
        vars.push(("ANYRIG_PORT".to_owned(), model.port.to_string()));
    }
    Item {
        number: 1,
        words: server::words(model, &Model::container(unit), model.docker),
        vars,
    }
}

fn on_record(records: &Records, id: &RecordId) -> Result<Record, Refusal> {
    let its = records.sound.iter().find(|record| record.id == *id);
    its.cloned().ok_or_else(|| {
        Refusal::new(
            Cause::NotFound,
            format!("There is no server {id}"),
            "See all of them: anyrig ps",
        )
    })
}

async fn rent(
    engine: &Engine,
    model: &Model,
    rents: &Rents,
    stops: &Stops,
) -> Result<Record, Refusal> {
    let config = config_of(engine, rents.file.as_ref(), rents.folder.as_deref())?;
    let mut labels = rents.labels.clone();
    labels
        .entry("model".to_owned())
        .or_insert_with(|| model.name.clone());
    let request = Request {
        name: model.name.clone(),
        description: rents.description.clone(),
        project: rents.project.clone(),
        labels,
        profile: rents.profile.clone(),
        server_type: rents.server_type.clone(),
        region: rents.region.clone(),
        capacity: rents.capacity,
        time: rents.time,
        max_usd: rents.max_usd,
        key: Some(model.server_key()),
    };
    let order = Order {
        provider: &rents.provider,
        profile: &rents.profile,
        config: &config,
        shared: None,
        // Its one start is under way before anybody else could ask for its end.
        goes_on: &|| Ok(true),
    };
    let started = many::start(engine, &order, &[request], stops).await?;
    let started = started.into_iter().next();
    let started = started.ok_or_else(|| Refusal::internal("A start gave no result"))??;
    Ok(started.record)
}
