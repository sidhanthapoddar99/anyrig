//! The work itself, on its own thread.

use std::cell::Cell;

use anyrig_base::steps;
use anyrig_config::Config;
use anyrig_lifecycle::{Lifecycle, Progress, Request, Size, StartedAny};
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    server::Server as Its,
    words::{clean, cost, count},
};
use jiff::Timestamp;

use super::{
    Fact, Left, StepState,
    handle::{Failed, Finished, Handle},
};
use crate::{
    Engine, Login, Settled,
    choose::Chosen,
    end,
    extend::Extended,
    find::Server,
    form::Wrong,
    run,
    start::{self, How, Rental, look_at},
};

pub(super) const START_STEPS: [&str; 3] = [
    "Ask the provider for the server",
    "Wait until it answers",
    "Let the server prove that it ends by itself",
];
pub(super) const EXTEND_STEPS: [&str; 1] =
    ["Ask for the later end, and read it back from the server"];

/// What a person asked for, and the price that they saw with it.
pub(super) struct Asked {
    pub(super) account: String,
    pub(super) request: Request,
    /// Which servers will do.
    pub(super) how: How,
    pub(super) size: Option<Size>,
    pub(super) seen: Usd,
    /// Why it should run there, when anyrig chose the place.
    pub(super) chosen: Option<Chosen>,
}

pub(super) fn start(handle: &Handle, config: Config, asked: Asked) -> Result<Finished, Failed> {
    let Asked {
        account,
        request,
        how,
        size,
        seen,
        chosen,
    } = asked;
    let chosen = chosen.as_ref();
    handle.at(0);
    let limit = request.max_usd;
    let home = handle.shared.home.clone();
    let login = &config.accounts[&account];
    let provider = handle.shared.providers.of(login, &home);
    let provider = provider.map_err(|why| nothing(Wrong::told(why)))?;
    let engine = Engine::open(handle.shared.providers, home, config);
    let engine = engine.map_err(|why| nothing(why.into()))?;
    let done = run(async {
        let settled = engine.look_first(engine.login(&account)).await?;
        notes(handle, &settled);
        let now = look_at(&engine.life(&*provider), &request, size, how).await?;
        let quote = &now.quote;
        let heard = start::Heard::of(quote.servers.len());
        let say = |progress| {
            // Of several, the slowest says how far they are.
            if heard.hears(progress) {
                handle.at(match progress {
                    Progress::Made => 1,
                    Progress::Answered => 2,
                });
            }
        };
        let life = Lifecycle {
            progress: &say,
            ..engine.life(&*provider)
        };
        if !quote.is_reused {
            let most = quote
                .most
                .ok_or_else(|| Refusal::internal("What this can cost at most is not known"))?;
            is_as_seen(most, seen)?;
        }
        steps::reached("up.agreed");
        let StartedAny { started, fell_back } = now.start(&life, &handle.stop).await?;
        if let Some(chosen) = chosen
            && let Some(note) = chosen.keep(&engine, &started.servers, started.is_reused)
        {
            handle.change(|job| job.notes.push(note));
        }
        let its = Rental::done(started, size, &account, settled, &engine)?;
        Ok(its.because(chosen).fell_back(fell_back))
    });
    let rented = done.map_err(|why: Refusal| Failed {
        left: left_of_a_start(&engine, handle),
        wrong: Wrong::told(match chosen {
            Some(chosen) => chosen.failed(&engine, why, limit),
            None => engine.with_leftovers(why),
        }),
    })?;
    Ok(Finished {
        title: match rented.outcome() {
            start::Outcome::Reused => format!("{} still runs", clean(rented.name())),
            start::Outcome::Taken => format!("{} waited in its pool", clean(rented.name())),
            _ => format!("{} was started", clean(rented.name())),
        },
        says: rented.says(),
        facts: Fact::all(rented.next()),
        servers: rented.servers(),
    })
}

/// Says what was found out about other servers.
fn notes(handle: &Handle, settled: &[Settled]) {
    if !settled.is_empty() {
        let notes = settled.iter().map(Settled::text);
        handle.change(|job| job.notes.extend(notes));
    }
}

/// Refuses what could cost more than the person saw when they agreed.
fn is_as_seen(most: Usd, seen: Usd) -> Result<(), Refusal> {
    if most <= seen {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::CapReached,
        format!(
            "The price rose since you saw it. It could cost {} now, and you agreed to {}",
            cost(most),
            cost(seen)
        ),
        "Look at the new price, and start it again if you still want it",
    ))
}

fn nothing(wrong: Wrong) -> Failed {
    Failed {
        wrong,
        left: Left::nothing("Nothing was started."),
    }
}

/// What the records say about a start that did not work. An earlier start with the same key may have left a
/// server too, such as one whose program was killed.
fn left_of_a_start(engine: &Engine, handle: &Handle) -> Left {
    let servers = handle.stop.servers();
    if servers.is_empty() {
        let Ok(open) = engine.store.list(true) else {
            return Left::nothing(
                "anyrig cannot read its records, so nobody can tell whether an earlier start with this form \
                 left a server. Look at the list of servers",
            );
        };
        let with_key = open.sound.into_iter().filter(|record| {
            let request = record.server().and_then(|server| server.request.as_ref());
            record.requester == engine.node && request.is_some_and(|its| its.key == handle.key)
        });
        return may_run(with_key.map(|record| record.id).collect());
    }
    let (mut left, mut had_one) = (Vec::new(), false);
    for id in servers {
        match engine.store.get(id) {
            Ok(Some(Row::Sound(record))) if !record.is_open() => {
                // One that its provider took back during the start has no ID, and it ran all the same.
                let ran = |it: &Its| it.provider_id.is_some() || it.started_at.is_some();
                had_one |= record.server().is_some_and(ran);
            }
            _ => left.push(id.clone()),
        }
    }
    if !left.is_empty() {
        return may_run(left);
    }
    Left::nothing(match (had_one, servers.len()) {
        (false, _) => "Nothing was started.",
        (true, 1) => "The provider says that the server is gone again.",
        (true, _) => "The provider says that all of them are gone again.",
    })
}

/// These servers may still cost money, and how a person ends them.
pub(super) fn may_run(servers: Vec<RecordId>) -> Left {
    let ids: Vec<_> = servers.iter().map(RecordId::as_str).collect();
    let says = match ids.as_slice() {
        [] => "Nothing was started.".to_owned(),
        [id] => format!(
            "Server {id} may still run and cost money. anyrig settles it before its next start. To end it now: \
             anyrig down {id}"
        ),
        several => format!(
            "These servers may still run and cost money: {}. End each one again",
            several.join(", ")
        ),
    };
    Left {
        may_run: servers,
        says,
    }
}

pub(super) fn extend(
    handle: &Handle,
    name: &str,
    id: &RecordId,
    until: Timestamp,
    seen: Usd,
) -> Result<Finished, Failed> {
    handle.at(0);
    let shared = &handle.shared;
    let opened = shared
        .config()
        .and_then(|config| Engine::open(shared.providers, shared.home.clone(), config));
    let engine = opened.map_err(|why| still_runs(name, id, None, None, why))?;
    let reached = Cell::new(None);
    let work = || {
        let server = crate::find::one(&engine, id.as_str())?;
        let pays = Login {
            provider: &server.provider,
            profile: &server.profile,
        };
        notes(handle, &run(engine.look_first(pays))?);
        reached.set(money_until(&engine, id));
        let provider = engine.provider(&server.provider, &server.profile)?;
        let life = engine.life(&*provider);
        is_as_seen(life.quote_extension(id, until)?.most, seen)?;
        let longer = run(life.extend(id, until))?;
        Extended::done(longer, &engine)
    };
    let extended = work().map_err(|why| still_runs(name, id, Some(&engine), reached.get(), why))?;
    Ok(Finished {
        title: format!("{name} ends later now"),
        says: extended.says(),
        facts: Vec::new(),
        servers: vec![id.clone()],
    })
}

fn money_until(engine: &Engine, id: &RecordId) -> Option<Timestamp> {
    match engine.store.get(id) {
        Ok(Some(Row::Sound(record))) => record.server().map(|server| server.reserved_end),
        _ => None,
    }
}

/// An extension that did not work leaves a server that runs on. Its record says until when. `reached` is how far its
/// money reached before: only when it reaches further now can the server hold the new end.
fn still_runs(
    name: &str,
    id: &RecordId,
    engine: Option<&Engine>,
    reached: Option<Timestamp>,
    why: Refusal,
) -> Failed {
    let record = engine.and_then(|engine| match engine.store.get(id) {
        Ok(Some(Row::Sound(record))) => Some((engine.view(), record)),
        _ => None,
    });
    let server = record
        .as_ref()
        .and_then(|(view, record)| Some((view, record.server()?, record.is_open())));
    let says = match server {
        Some((_, _, false)) => "The provider says that the server is gone.".to_owned(),
        Some((view, server, true)) => match server.proved_end {
            Some(end) if server.reserved_end > reached.unwrap_or(end) => format!(
                "{name} runs on and costs money. It ends by itself at its old end, {}, or at the new one.",
                view.when(end)
            ),
            Some(end) => format!(
                "{name} runs on and costs money until it ends by itself: {}.",
                view.when(end)
            ),
            None => format!("{name} may still run and cost money, and its end is not proved."),
        },
        None => format!("{name} may still run and cost money."),
    };
    let is_gone = matches!(server, Some((_, _, false)));
    Failed {
        wrong: Wrong::told(why),
        left: Left {
            may_run: if is_gone {
                Vec::new()
            } else {
                vec![id.clone()]
            },
            says,
        },
    }
}

pub(super) fn end(handle: &Handle, servers: Vec<Server>) -> Result<Finished, Failed> {
    handle.change(|job| {
        for step in &mut job.steps {
            step.state = StepState::Now;
        }
    });
    let ids: Vec<_> = servers.iter().map(|server| server.id.clone()).collect();
    let shared = &handle.shared;
    let (engine, note) =
        end::open(shared.providers, shared.home.clone(), &ids).map_err(|why| Failed {
            wrong: why.into(),
            left: may_run(ids.clone()),
        })?;
    if let Some(note) = note {
        handle.change(|job| job.notes.push(note));
    }
    let ends = run(async {
        let heard = |at: usize, end: &Result<_, Refusal>| {
            let state = if end.as_ref().is_err_and(|why| why.cause != Cause::KeyLeft) {
                StepState::NotDone
            } else {
                StepState::Done
            };
            handle.change(|job| job.steps[at].state = state);
        };
        Ok::<_, Refusal>(end::all(&engine, &servers, &heard).await)
    });
    let (ends, settled) = ends.map_err(|why| Failed {
        wrong: why.into(),
        left: may_run(ids.clone()),
    })?;
    notes(handle, &settled);
    let ended = ids.clone();
    let failed = ids.into_iter().zip(&ends);
    let failed =
        failed.filter(|(_, end)| end.as_ref().is_err_and(|why| why.cause != Cause::KeyLeft));
    let failed: Vec<_> = failed.map(|(id, _)| id).collect();
    let title = together(&servers);
    let is_one = servers.len() == 1;
    let gone = end::Downed::of(servers, ends, &[]).map_err(|why| Failed {
        wrong: why.into(),
        left: if failed.is_empty() {
            Left::nothing("The provider says that it is gone.")
        } else {
            may_run(failed)
        },
    })?;
    let lines = gone.text();
    let lines: Vec<_> = lines.lines().map(|line| format!("{line}.")).collect();
    Ok(Finished {
        title: format!("{title} {} gone", if is_one { "is" } else { "are" }),
        says: lines.join(" "),
        facts: Vec::new(),
        servers: ended,
    })
}

/// One server by its name, and several by their number.
pub(super) fn together(servers: &[Server]) -> String {
    match servers {
        [one] => one
            .name
            .as_deref()
            .map_or_else(|| one.id.to_string(), clean),
        several => count(several.len(), "server"),
    }
}
