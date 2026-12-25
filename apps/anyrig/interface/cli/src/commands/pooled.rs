//! `anyrig up --pool`: a server that waits already, or an ordinary start when none does.

use anyrig_actions::{
    Engine,
    extend::{Extended, cut_off},
    start::Rented,
};
use anyrig_base::home::Home;
use anyrig_fleets::pool::{self, Ask};
use anyrig_lifecycle::HandOver;
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
};
use jiff::SignedDuration;

use crate::{
    ask::Consent,
    commands::{
        PROVIDERS,
        up::{How, Up, opted_in},
    },
    output::{Answer, Output},
    signals,
};

/// Gives a waiting server away and answers with it. When none is ready it gives back the ordinary start that
/// takes its place, with the kind of server that the pool has.
pub(super) fn take(up: &Up, name: &str, output: Output) -> Result<Option<Up>, Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    opted_in(&config, output)?;
    let Some(settings) = config.pools.get(name).cloned() else {
        return Err(Refusal::new(
            Cause::NotFound,
            format!("config.toml has no pool called {name}"),
            "See them: anyrig pools",
        ));
    };
    let has_a_kind = up.server_type.is_some() || up.need.is_some() || up.region.is_some();
    if has_a_kind || up.account.is_some() {
        return Err(Refusal::new(
            Cause::Usage,
            "A pool says itself which server it has, and on which account",
            "Leave out --pool, or leave out --type, --need, --region and --account",
        ));
    }
    let mut ordinary = up.clone();
    ordinary.pool = None;
    ordinary.account.clone_from(&settings.account);
    ordinary.region.clone_from(&settings.region);
    ordinary.server_type.clone_from(&settings.server_type);
    ordinary.need = match &settings.need {
        None => None,
        Some(need) => Some(need.parse().map_err(|why: String| {
            Refusal::new(
                Cause::Config,
                format!("`pools.{name}.need` in config.toml cannot be used: {why}"),
                "Correct that line",
            )
        })?),
    };
    if settings.spot {
        ordinary.capacity = How::Spot;
    }
    // It fills in the name, the project and the labels as for every start, and refuses what the project's file
    // does not allow.
    let mut wanted = ordinary.wanted();
    if wanted.server_type.is_none() {
        // The type of a need is chosen by the pool, and only the name is made from it here.
        wanted.server_type = Some(name.to_owned());
    }
    let (account, request) = wanted.request(&config).map_err(|wrong| wrong.refusal)?;
    // More time costs more, so somebody has to be there to agree to it before a server is taken.
    let wish = match up.time {
        Some(time) => Some((time, Consent::of(up.yes, output)?)),
        None => None,
    };
    let engine = Engine::open(PROVIDERS, home, config)?;
    let ask = Ask {
        to: HandOver {
            name: request.name,
            description: request.description,
            project: request.project,
            labels: request.labels,
        },
        key: up.key.clone(),
    };
    let taken = anyrig_actions::run(pool::take(&engine, name, &ask))?;
    let Some(taken) = taken else {
        if !output.json {
            output.note(&format!(
                "no server of pool {name} is ready, so this starts an ordinary one"
            ));
        }
        return Ok(Some(ordinary));
    };
    let mut record = taken.record;
    // Without a wish the server keeps the time that it has.
    if let Some((time, consent)) = wish.filter(|_| !taken.is_reused) {
        match longer(&engine, &record, time, consent, output) {
            Ok(Some(later)) => record = later,
            Ok(None) => {}
            // It is there and paid for, so it is given out all the same.
            Err(why) if !output.json => {
                output.note(&format!("it keeps the end that it has: {}", why.message));
            }
            Err(_) => {}
        }
    }
    output.answer(&Rented::taken(record, account, &engine)?)?;
    Ok(None)
}

/// Gives the server more time when it has less than was asked for, once somebody has seen what that adds and
/// agreed. Nothing when it has enough.
fn longer(
    engine: &Engine,
    record: &Record,
    time: SignedDuration,
    consent: Consent,
    output: Output,
) -> Result<Option<Record>, Refusal> {
    let Some(end) = pool::later(engine, record, time)? else {
        return Ok(None);
    };
    let account = &record.account;
    let provider = engine.provider(&account.provider, &account.profile)?;
    let life = engine.life(&*provider);
    if !output.json {
        let plan = Extended::planned(life.quote_extension(&record.id, end)?, engine)?;
        output.note(&format!(
            "{} was ready, and it is yours. More time costs more",
            record.name
        ));
        output.print(&plan.text());
        consent.ask("Extend it?", "nothing more is set aside")?;
    }
    let longer = anyrig_actions::run(async {
        let id = record.id.clone();
        signals::watch(output, move || Some(cut_off(&id)))?;
        life.extend(&record.id, end).await
    })?;
    Ok(Some(longer.record))
}
