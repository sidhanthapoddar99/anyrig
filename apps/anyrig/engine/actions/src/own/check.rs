//! Asking the person's own servers how they are, all at once, so that one that is off holds up no other.

use std::time::Duration;

use anyrig_access::{Checkup, Host, LIMITS, Limits, Remains};
use anyrig_base::home::Home;
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    own::{Asked, Reach},
    record::{Body, Record},
    words::clean,
};

use schemars::JsonSchema;
use serde::Serialize;

use super::{known, listed};
use crate::{
    Engine, Providers,
    ask::{Ask, at_once},
};

/// How long one server may take for all of it.
pub const LIMIT: Duration = Duration::from_secs(10);
/// How long the connection may take. The lookup of a name is not in it, so the limit above is needed too.
const CONNECT: Duration = Duration::from_secs(8);

/// Why a server could not be asked, by its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Trouble {
    pub name: String,
    pub why: Refusal,
}

/// Asks these servers, or all of them, and writes down what each one said. It gives back what went wrong. A
/// server that is off is such an answer and stops nothing.
pub fn check(providers: Providers, home: &Home, names: &[String]) -> Result<Vec<Trouble>, Refusal> {
    let engine = Engine::to_look(providers, home.clone())?;
    // An error in the file would look as if there were no servers.
    let config = engine.read_config()?;
    let mut troubles = Vec::new();
    let mut records = known(&engine)?;
    if !names.is_empty() {
        for name in names {
            let is_it = |record: &Record| record.name == *name || record.id.as_str() == name;
            if !records.iter().any(is_it) {
                listed(&engine, name)?;
                return Err(anyrig_access::not_confirmed(name));
            }
        }
        records.retain(|record| {
            names.contains(&record.name) || names.iter().any(|name| *name == record.id.as_str())
        });
    }
    // One without an entry has no address any more, and the list says so by itself.
    records
        .retain(|record| names.contains(&record.name) || config.servers.contains_key(&record.name));
    let asks = records.iter().map(|record| {
        let (home, record) = (home.clone(), record.clone());
        let name = clean(&record.name);
        let ask: Ask<Checkup> = Box::new(move || {
            let engine = Engine::to_look(providers, home)?;
            crate::run(async { patient(&engine, &record).check().await })
        });
        (name, ask)
    });
    let answers = at_once(asks.collect(), LIMIT);
    for (record, answer) in records.iter().zip(answers) {
        let name = record.name.clone();
        let checkup = match answer {
            Ok(checkup) => checkup,
            Err(why) if why.cause == Cause::Unreachable => Checkup {
                asked: Asked {
                    at: engine.now(),
                    reach: Reach::NotReachable,
                },
                checked: None,
                problem: Some(why),
            },
            Err(why) => {
                troubles.push(Trouble { name, why });
                continue;
            }
        };
        write_down(&engine, &record.id, &checkup)?;
        if checkup.asked.reach == Reach::Reachable {
            troubles.extend(look_at_lost(&engine, record)?);
        }
        if let Some(why) = checkup.problem {
            troubles.push(Trouble { name, why });
        }
    }
    Ok(troubles)
}

/// The same server with less patience, because a person waits for all of them.
fn patient<'a>(engine: &'a Engine, record: &'a Record) -> Host<'a> {
    Host {
        limits: Limits {
            connect: CONNECT,
            ..LIMITS
        },
        ..engine.host(record)
    }
}

/// Keeps the last answer. What the server said about itself stays when it is off now, with the time of then.
fn write_down(engine: &Engine, id: &RecordId, checkup: &Checkup) -> Result<(), Refusal> {
    let Some(Row::Sound(mut record)) = engine.store.get(id)? else {
        return Ok(());
    };
    if let Body::OwnServer(own) = &mut record.body {
        own.asked = Some(checkup.asked.clone());
        if let Some(checked) = &checkup.checked {
            own.checked = Some(checked.clone());
        }
    }
    record.changed_at = engine.now();
    engine.store.write(|write| write.put(&record))
}

/// Asks what became of the runs that nobody follows any more, and closes those of which nothing is left.
fn look_at_lost(engine: &Engine, record: &Record) -> Result<Vec<Trouble>, Refusal> {
    let host = patient(engine, record);
    host.settle_runs()?;
    let mut troubles = Vec::new();
    for run in host.open_runs()? {
        let is_lost = matches!(&run.body, Body::Run(its) if its.lost_at.is_some());
        if !is_lost {
            continue;
        }
        let why = match crate::run(async { host.look_at_run(&run.id).await }) {
            Ok(looked) => match looked.remains {
                Remains::NotKnown(why) => Refusal::new(
                    Cause::CannotTell,
                    format!("Nobody can tell whether run {} still runs: {why}", run.id),
                    format!(
                        "Look at it: anyrig exec {} -- ps -ef. When nothing of it is there, close it: anyrig stop \
                         {} --close",
                        record.id, run.id
                    ),
                ),
                _ => continue,
            },
            Err(why) => why,
        };
        troubles.push(Trouble {
            name: record.name.clone(),
            why,
        });
    }
    Ok(troubles)
}
