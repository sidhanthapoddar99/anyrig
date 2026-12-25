//! What a run used, and the advice, as every face shows them.

use anyrig_base::{home::Home, lock::Lock};
use anyrig_provider_contract::Offer;
use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    record::Body,
    specs::NOT_KNOWN,
    used::RunUse,
    words::{bytes, span},
};
use jiff::SignedDuration;

use crate::{
    advice::{advise, cost_text, memory, tenths},
    runs::{run, used},
    view::{Fact, RunReport},
};

/// What stands there for a run whose anyrig died, or whose connection broke.
pub(crate) const NO_END: &str =
    "Nobody saw how it ended, so nobody can tell how long it ran or what it used.";

/// What this run used. The prices come from whoever has a list, and without one no type is named.
pub fn of_run(
    home: &Home,
    store: &Store,
    id: &RecordId,
    prices: Option<&[Offer]>,
) -> Result<RunReport, Refusal> {
    // Before the record is read, because a run that ends in between then still counts as one that runs.
    let is_followed = Lock::is_held(&home.lock(id.as_str()))?;
    let record = run(store, id)?;
    let Body::Run(its) = &record.body else {
        return Err(Refusal::internal("The record of a run is no run"));
    };
    let used = used(store, id)?;
    let advice = match &used {
        Some(used) => Some(advise(used, &store.run_uses()?, prices)),
        None => None,
    };
    let server_name = match store.get(&its.server)? {
        Some(Row::Sound(server)) => Some(server.name),
        Some(Row::Damaged(_)) | None => None,
    };
    let state = if is_followed {
        "It still runs."
    } else {
        NO_END
    };
    let facts = used
        .as_ref()
        .map_or_else(|| vec![fact("State", state)], facts);
    Ok(RunReport {
        run: record.id.clone(),
        server: its.server.clone(),
        server_name,
        command: its.command.clone(),
        used,
        advice,
        facts,
        no_prices: None,
    })
}

/// The same for one that is kept, out of a list. It names no server, because whoever shows a list knows that one.
pub(crate) fn kept(used: &RunUse, all: &[RunUse]) -> RunReport {
    RunReport {
        run: used.run.clone(),
        server: used.server.clone(),
        server_name: None,
        command: used.command.clone(),
        advice: Some(advise(used, all, None)),
        facts: facts(used),
        used: Some(used.clone()),
        no_prices: None,
    }
}

fn fact(name: &'static str, value: impl Into<String>) -> Fact {
    Fact {
        name,
        value: value.into(),
    }
}

/// Everything about its use. What nobody saw says so.
fn facts(used: &RunUse) -> Vec<Fact> {
    let known = |text: Option<String>| text.unwrap_or_else(|| NOT_KNOWN.to_owned());
    let machine = &used.machine;
    let time = |seconds: u64| {
        span(SignedDuration::from_secs(
            seconds.try_into().unwrap_or(i64::MAX),
        ))
    };
    let highest = if used.every_second {
        "at most"
    } else {
        "at most when somebody looked"
    };
    let cores = used.cores_p95.zip(used.cores_peak).map(|(most, peak)| {
        let has = machine
            .cpus
            .map_or_else(String::new, |has| format!(" of {has}"));
        format!(
            "{}{has} for 95% of the time, {highest} {}",
            tenths(most),
            tenths(peak)
        )
    });
    let in_use = used.memory_peak_mib.map(|peak| {
        format!(
            "{} of {}, {highest}",
            memory(Some(peak)),
            memory(machine.memory_mib)
        )
    });
    let gpu = match used.gpus {
        Some(0) => Some("none".to_owned()),
        Some(count) => used
            .gpu_p95
            .zip(used.gpu_memory_peak_mib)
            .map(|(busy, peak)| {
                let whose = if count == 1 {
                    "of it".to_owned()
                } else {
                    format!("of all {count}")
                };
                format!(
                    "{}% {whose} for 95% of the time, {} in use {highest}",
                    busy / 10,
                    memory(Some(peak))
                )
            }),
        None => None,
    };
    let seen = match (used.seconds_seen, used.seconds) {
        (0, _) => "nobody looked at the server while it ran".to_owned(),
        (seen, all) if seen >= all => "all of it".to_owned(),
        (seen, all) => format!("{} of {}", time(seen), time(all)),
    };
    let moved = |its: Option<u64>| known(its.map(bytes));
    let cost = if used.server_type.is_some() {
        "The machine's cost while it ran"
    } else {
        // Nobody bills it.
        "Its cost by your own price"
    };
    vec![
        fact("Ran for", time(used.seconds)),
        fact("Seen", seen),
        fact("Cores", known(cores)),
        fact("Memory", known(in_use)),
        fact("GPU", known(gpu)),
        fact("Received", moved(used.net_in)),
        fact("Sent", moved(used.net_out)),
        fact("Written to disk", moved(used.disk_written)),
        fact(
            "Machine",
            match (&used.server_type, &used.region) {
                (Some(server_type), Some(region)) => format!("{server_type} in {region}"),
                _ => "your own".to_owned(),
            },
        ),
        fact(cost, cost_text(used)),
        fact(
            "Alone on it",
            if used.alone {
                "yes"
            } else {
                "no, another command ran at the same time, and the numbers belong to both"
            },
        ),
    ]
}
