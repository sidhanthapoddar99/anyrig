//! `anyrig up --pool`: a server that waits already, or an ordinary start when none does.

use anyrig_actions::{
    Engine,
    extend::{Extended, cut_off},
    start::{Rental, Rented},
};
use anyrig_base::home::Home;
use anyrig_fleets::pool::{self, Ask};
use anyrig_lifecycle::HandOver;
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    words::clean,
};
use jiff::SignedDuration;

use crate::{
    ask::Consent,
    commands::PROVIDERS,
    output::{Answer, Output},
    renting::{Kind, opted_in},
    signals,
};

/// What `anyrig up` was asked for beside the pool.
pub(super) struct Asks<'a> {
    pub(super) kind: &'a Kind,
    pub(super) key: Option<&'a str>,
    pub(super) yes: bool,
}

/// Gives a waiting server away and answers with it. When none is ready it gives back the kind of server that the pool
/// has, for an ordinary start in its place.
pub(super) fn take(up: &Asks<'_>, name: &str, output: Output) -> Result<Option<Kind>, Refusal> {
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
    let ordinary = up.kind.like(name, &settings)?;
    // More time costs more, so somebody has to be there to agree to it before a server is taken.
    let wish = match up.kind.time() {
        Some(time) => Some((time, Consent::of(up.yes, output)?)),
        None => None,
    };
    let engine = Engine::open(PROVIDERS, home, config)?;
    let view = pool::one(&engine, name)?;
    // It fills in the name, the project and the labels as for every start, and refuses what the project's file does not
    // allow. The place is the one that was chosen when the pool was turned on.
    let mut wanted = ordinary.wanted(up.key, None);
    wanted.account = view.account.or(wanted.account);
    wanted.region = view.region.or(wanted.region);
    wanted.server_type = view.server_type.or_else(|| Some(name.to_owned()));
    let (account, request) = wanted
        .request(&engine.config)
        .map_err(|wrong| wrong.refusal)?;
    let ask = Ask {
        to: HandOver {
            name: request.name,
            description: request.description,
            project: request.project,
            labels: request.labels,
        },
        key: up.key.map(ToOwned::to_owned),
    };
    let taken = anyrig_actions::run(pool::take(&engine, name, &ask))?;
    // It fills the gap, or starts nothing where the pool has reached its limit.
    super::carry_on(&engine);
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
    let its = Rented::taken(record, account, &engine)?;
    output.answer(&Rental::One(Box::new(its)))?;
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
            clean(&record.name)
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
