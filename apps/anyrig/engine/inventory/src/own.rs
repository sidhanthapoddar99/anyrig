//! The person's own servers: what the file says of each, what anyrig found out, and what the hours that it used
//! there cost. None of it is money that a provider bills, so it is in no total and in no cap.

use std::collections::{BTreeMap, BTreeSet};

use anyrig_config::Config;
use anyrig_types::{
    id::RecordId,
    money::Usd,
    own::OWN,
    record::{Body, EndedBy, Record, Run},
};
use jiff::{SignedDuration, Timestamp};

use crate::{standing::OwnState, view::OwnServerView};

/// One view for each entry of the file, and one for each server that is known and stands there no more.
pub(crate) fn own_servers(
    config: &Config,
    records: &[Record],
    now: Timestamp,
) -> Vec<OwnServerView> {
    let known = || {
        records
            .iter()
            .filter(|record| record.own_server().is_some() && record.is_open())
    };
    let listed = config.servers.iter().map(|(name, server)| {
        let record = known().find(|record| record.name == *name);
        OwnServerView {
            ssh: Some(server.ssh.clone()),
            description: server.description.clone(),
            price_per_hour: server.usd_per_hour,
            folder: Some(server.work_folder().to_owned()),
            via: server.via.clone(),
            tunnel: server.tunnel.clone(),
            ..found_out(name, record, records, now)
        }
    });
    let left = known().filter(|record| !config.servers.contains_key(&record.name));
    let left = left.map(|record| OwnServerView {
        state: OwnState::NotInTheFile,
        next: OwnState::NotInTheFile.next(&record.name),
        ..found_out(&record.name, Some(record), records, now)
    });
    listed.chain(left).collect()
}

/// What stands in the records about it.
fn found_out(
    name: &str,
    record: Option<&Record>,
    records: &[Record],
    now: Timestamp,
) -> OwnServerView {
    let own = record.and_then(Record::own_server);
    let checked = own.and_then(|own| own.checked.as_ref());
    let asked = own.and_then(|own| own.asked.as_ref());
    let id = record.map(|record| record.id.clone());
    let runs: Vec<_> = records
        .iter()
        .filter_map(|record| match &record.body {
            Body::Run(run) if Some(&run.server) == id.as_ref() => Some((record, run)),
            _ => None,
        })
        .collect();
    let used = Used::by(&runs, now);
    let state = match (own, asked) {
        (None, _) => OwnState::NotConfirmed,
        (Some(_), None) => OwnState::NotAsked,
        (Some(_), Some(asked)) => asked.reach.into(),
    };
    OwnServerView {
        id,
        name: name.to_owned(),
        ssh: None,
        description: String::new(),
        price_per_hour: None,
        state,
        next: state.next(name),
        host_key_fingerprint: own.map(|own| own.fingerprint.clone()),
        asked_at: asked.map(|asked| asked.at),
        checked_at: checked.map(|checked| checked.at),
        system: checked.and_then(|checked| checked.system.clone()),
        specs: checked.map(|checked| checked.specs.clone()),
        has: checked.map(|checked| checked.specs.text()),
        free_memory_mib: checked.and_then(|checked| checked.free_memory_mib),
        free_disk_mib: checked.and_then(|checked| checked.free_disk_mib),
        load_percent: checked.and_then(|checked| checked.load_percent),
        tools_missing: checked.and_then(|checked| checked.tools_missing.clone()),
        clock_off_seconds: checked.and_then(|checked| checked.clock_off_seconds),
        folder: None,
        via: None,
        tunnel: None,
        open_runs: runs
            .iter()
            .filter(|(_, run)| run.ended_at.is_none())
            .count(),
        seconds_used: used.as_ref().map(|used| used.seconds),
        cost: used.map(|used| used.cost),
    }
}

/// From when to when a run took place. Nothing when nobody saw its end.
fn span_of(record: &Record, run: &Run, now: Timestamp) -> Option<(Timestamp, Timestamp)> {
    let was_not_seen = matches!(run.ended_by, Some(EndedBy::NotSeen | EndedBy::Restart));
    if was_not_seen || (run.ended_at.is_none() && run.lost_at.is_some()) {
        return None;
    }
    let end = run.ended_at.unwrap_or(now);
    Some((record.created_at, end.max(record.created_at)))
}

/// What a run on an own server cost: its time at the price that counted when it began. Nothing when that cannot
/// be told, and for a run on a rented server, whose cost stands with the server.
pub(crate) fn cost_of(record: &Record, run: &Run, now: Timestamp) -> Option<Usd> {
    if record.account.provider != OWN {
        return None;
    }
    let (from, to) = span_of(record, run, now)?;
    run.price_per_hour?.per_hour_for(to.duration_since(from))
}

struct Used {
    seconds: u64,
    cost: Usd,
}

impl Used {
    /// The time in which at least one run was open, and what that cost. Two runs at once count once, because the
    /// machine runs only once. When their prices differ, the higher one counts for that time.
    fn by(runs: &[(&Record, &Run)], now: Timestamp) -> Option<Self> {
        let mut spans = Vec::new();
        for (record, run) in runs {
            let (from, to) = span_of(record, run, now)?;
            spans.push((from, to, run.price_per_hour?));
        }
        // Between two edges next to each other the same runs are open.
        let edges: BTreeSet<_> = spans
            .iter()
            .flat_map(|(from, to, _)| [*from, *to])
            .collect();
        let edges: Vec<_> = edges.into_iter().collect();
        let mut times: BTreeMap<Usd, SignedDuration> = BTreeMap::new();
        for pair in edges.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let open = spans.iter().filter(|(a, b, _)| *a <= from && to <= *b);
            if let Some(price) = open.map(|(_, _, price)| *price).max() {
                let time = times.entry(price).or_default();
                *time = time.checked_add(to.duration_since(from))?;
            }
        }
        let mut used = Self {
            seconds: 0,
            cost: Usd::ZERO,
        };
        for (price, time) in times {
            used.cost = used.cost.checked_add(price.per_hour_for(time)?)?;
            used.seconds += u64::try_from(time.as_secs()).ok()?;
        }
        Some(used)
    }
}

/// The name that each own server has now, for its runs and copies. One that was taken out keeps its last one.
pub(crate) fn names(records: &[Record]) -> impl Iterator<Item = (RecordId, String)> {
    records
        .iter()
        .filter(|record| record.own_server().is_some())
        .map(|record| (record.id.clone(), record.name.clone()))
}

#[cfg(test)]
mod tests {
    use anyrig_types::{id::NodeId, record::RECORD_VERSION, server::Account};

    use super::*;

    fn run(from: i64, to: Option<i64>, price: &str) -> Record {
        let at = |second| Timestamp::from_second(second).expect("a time");
        let id = RecordId::from_parts(from.unsigned_abs(), [1; 10]);
        let node = NodeId::from_key_hash(&[1; 32]);
        let run = Run {
            ended_at: to.map(at),
            exit_code: to.map(|_| 0),
            price_per_hour: Usd::parse(price),
            ..Run::new(id.clone(), Vec::new())
        };
        Record {
            version: RECORD_VERSION,
            id,
            owner: node.clone(),
            requester: node,
            name: "job".to_owned(),
            description: String::new(),
            project: None,
            account: Account {
                provider: OWN.to_owned(),
                profile: "homelab".to_owned(),
                account_id: String::new(),
            },
            labels: BTreeMap::new(),
            created_at: at(from),
            changed_at: at(from),
            body: Body::Run(run),
        }
    }

    fn used(records: &[Record], now: i64) -> Option<(u64, String)> {
        let runs: Vec<_> = records
            .iter()
            .filter_map(|record| match &record.body {
                Body::Run(run) => Some((record, run)),
                _ => None,
            })
            .collect();
        let used = Used::by(&runs, Timestamp::from_second(now).expect("a time"))?;
        Some((used.seconds, used.cost.to_string()))
    }

    #[test]
    fn two_runs_at_once_cost_the_machine_once_and_an_end_that_nobody_saw_is_not_known() {
        let hour = [run(0, Some(3600), "0.10"), run(0, Some(3600), "0.10")];
        assert_eq!(used(&hour, 9999), Some((3600, "$0.10".to_owned())));
        let apart = [run(0, Some(3600), "0.10"), run(1800, None, "0.10")];
        assert_eq!(used(&apart, 7200), Some((7200, "$0.20".to_owned())));
        let mut lost = run(0, None, "0.10");
        if let Body::Run(run) = &mut lost.body {
            run.lost_at = Some(Timestamp::UNIX_EPOCH);
        }
        assert_eq!(used(&[lost], 7200), None);
        assert_eq!(used(&[], 7200), Some((0, "$0.00".to_owned())));
    }
}
