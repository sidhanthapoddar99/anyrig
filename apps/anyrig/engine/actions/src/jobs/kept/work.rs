//! The making, the later date and the deletion themselves, with exactly what the person saw.

use anyrig_types::{cause::Refusal, words::clean};

use super::{KeptAct, Seen, bucket, snapshot};
use crate::{
    Engine, Login, Settled, find,
    jobs::{
        Fact, Left,
        handle::{Failed, Finished, Handle},
    },
    kept::{
        find as kept_find,
        make::{Kept, make},
        remove::{files_text, remove},
    },
    run,
};

pub(super) fn work(handle: &Handle, act: &KeptAct, seen: &Seen) -> Result<Finished, Failed> {
    handle.at(0);
    let failed = |why: Refusal| Failed {
        wrong: why.into(),
        left: Left::nothing(
            "What was made stands under Storage with its state. Until it is gone it costs money.",
        ),
    };
    let config = handle.shared.config().map_err(failed)?;
    let engine = Engine::open(handle.shared.providers, handle.shared.home.clone(), config);
    let engine = engine.map_err(failed)?;
    run(act_now(handle, &engine, act, seen)).map_err(failed)
}

async fn act_now(
    handle: &Handle,
    engine: &Engine,
    act: &KeptAct,
    seen: &Seen,
) -> Result<Finished, Refusal> {
    let done = |kept: Kept| Finished {
        title: format!("{} {}", kept.what.word(), clean(&kept.name)),
        says: kept.says(),
        facts: Fact::all(kept.facts()),
        servers: Vec::new(),
    };
    let date = || {
        seen.date
            .ok_or_else(|| Refusal::internal("The date is missing"))
    };
    match act {
        KeptAct::MakeBucket { .. } => {
            let (account, mut ask) = bucket(act)?.ask(engine)?;
            let settled = settle(handle, engine, engine.login(&account)).await?;
            ask.delete_on = date()?;
            let login = &engine.config.accounts[&account];
            let provider = engine.provider(&login.provider, &login.profile)?;
            let keeping = engine.keeping(&*provider);
            make(engine, &keeping, &ask, Some(seen.per_month), settled)
                .await
                .map(done)
        }
        KeptAct::MakeSnapshot { server, .. } => {
            let server = find::to_keep(engine, server.as_str())?;
            let its = &server.account;
            let pays = Login {
                provider: &its.provider,
                profile: &its.profile,
            };
            let settled = settle(handle, engine, pays).await?;
            let provider = engine.provider(&its.provider, &its.profile)?;
            let mut ask = snapshot(act).ask(engine, &*provider, &server).await?;
            ask.delete_on = date()?;
            let keeping = engine.keeping(&*provider);
            make(engine, &keeping, &ask, Some(seen.per_month), settled)
                .await
                .map(done)
        }
        KeptAct::Keep { what, id, .. } => {
            let found = kept_find::one(engine, *what, id.as_str())?;
            let provider = engine.provider(&found.provider, &found.profile)?;
            let record = engine.keeping(&*provider).keep_until(id, date()?).await?;
            Kept::done(record, Vec::new(), engine).map(done)
        }
        KeptAct::Delete { what, id } => {
            let found = kept_find::one(engine, *what, id.as_str())?;
            remove(engine, &found, Some(seen.files)).await?;
            let name = found.name.unwrap_or_else(|| id.to_string());
            Ok(Finished {
                title: format!("{} {} is gone", what.word(), clean(&name)),
                says: match seen.files {
                    0 => "Its provider says so.".to_owned(),
                    files => format!("Its provider says so. {} went with it.", files_text(files)),
                },
                facts: Vec::new(),
                servers: Vec::new(),
            })
        }
    }
}

/// Looks first at the login that pays, as before every start.
async fn settle(
    handle: &Handle,
    engine: &Engine,
    pays: Login<'_>,
) -> Result<Vec<Settled>, Refusal> {
    let settled = engine.look_first(pays).await?;
    if !settled.is_empty() {
        handle.change(|job| job.notes = settled.iter().map(|one| one.text()).collect());
    }
    Ok(settled)
}
