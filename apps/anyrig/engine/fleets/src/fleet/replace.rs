//! A server for a member that was lost, when somebody allowed that beforehand.

use anyrig_actions::Engine;
use anyrig_base::{steps, stop::Asked};
use anyrig_lifecycle::SHORTEST;
use anyrig_store::Records;
use anyrig_types::{
    cause::{Cause, Refusal},
    server::Group,
    words::count,
};

use crate::{
    agreed::{Order, all_read, sum},
    fleet::{Fleet, Member, WorkKind, pieces::Task},
};

/// Whether another server may still come for it.
pub(super) fn may_still_start(fleet: &Fleet, records: &Records) -> bool {
    fleet.replaced(records) < fleet.replaces && !fleet.tries.are_over()
}

/// Starts one server for a member that is gone, when the person allowed it. One at a time for each look, because a
/// provider that takes back many at once would take back the new ones too.
pub(super) async fn replace(
    engine: &Engine,
    fleet: &mut Fleet,
    tasks: &[Task],
    asked: &Asked,
) -> Result<(), Refusal> {
    let records = engine.store.list(false)?;
    let ended = engine.store.ends_asked()?;
    let members = fleet.members(&records);
    // Lost is only what its provider says is gone, before its time, and what nobody asked for. A server that does not
    // answer is not lost. One that never came has a place to fill too.
    let is_lost = |number: &u32| match members.get(number) {
        None => true,
        Some(one) => one.is_gone() && !ended.contains(one.record.id.as_str()),
    };
    let is_wanted = |number: &u32| fleet.has_work_for(*number, tasks);
    let place = (1..=fleet.wanted).find(|number| is_lost(number) && is_wanted(number));
    let Some(number) = place.filter(|_| fleet.replaces > 0) else {
        return Ok(());
    };
    if fleet.tries.are_over() {
        return Err(cannot(format!(
            "{} in a row gave none, so no lost server is replaced any more",
            count(fleet.tries.failed as usize, "start")
        )));
    }
    let replaced = fleet.replaced(&records);
    if replaced >= fleet.replaces {
        return Err(cannot(format!(
            "It has replaced {}, which is all it may",
            count(replaced as usize, "lost server")
        )));
    }
    let now = engine.now();
    let left = fleet.end.duration_since(now);
    if left < SHORTEST {
        return Err(cannot(
            "A lost server is not replaced, because the fleet ends within the hour".to_owned(),
        ));
    }
    if fleet.tries.waits(now) {
        return Err(cannot(fleet.why.clone().unwrap_or_else(|| {
            "The last start gave no server, so the next one waits a while".to_owned()
        })));
    }
    let shared = fleet.shared();
    // One that nobody can read may be the member that looks lost.
    all_read(&records, &shared.whose)?;
    let all = fleet.servers(&records);
    if all.iter().filter(|one| !one.is_gone()).count() >= fleet.wanted as usize {
        return Err(Refusal::internal("A fleet has more servers than places"));
    }
    let Some(group) = all.first().map(|one| one.group) else {
        return Err(Refusal::internal("A fleet has no first server"));
    };
    if fleet.is_ending(engine)? {
        return Ok(());
    }
    steps::reached("fleet.replacing");
    let of_it = all.iter().filter(|one| one.group.number == number).count();
    let used = sum(engine, &shared)?;
    let order = Order {
        what: &shared.whose,
        stop: fleet.gives_up(),
        name: &fleet.name,
        key: format!("{}{number}:{}", fleet.keys(), of_it + 1),
        time: left,
        max_usd: Some(fleet.max_usd.less(used.all())),
        size: None,
        place: Some(Group {
            number,
            ..group.clone()
        }),
        shared: Some(shared.clone()),
        there: None,
        but: &fleet.tries.not_there.clone(),
    };
    match fleet.agreed.start(engine, order, asked).await {
        Ok(_) => {
            fleet.tries.worked();
            steps::reached("fleet.replaced");
            Ok(())
        }
        Err(not_up) => {
            // Without room for it nothing was tried, and room may come back when another server ends.
            if not_up.is_a_no() {
                let there = not_up.there.map(|there| *there);
                fleet.tries.failed(there, engine.now());
            }
            Err(not_up.why)
        }
    }
}

fn cannot(what: String) -> Refusal {
    Refusal::new(Cause::Stopped, what, "Start another fleet for what is left")
}

impl Fleet {
    /// Whether a server at this place would have something to do.
    fn has_work_for(&self, number: u32, tasks: &[Task]) -> bool {
        self.work.kind == WorkKind::None
            || self.work.keeps
            || tasks.iter().any(|task| task.waits_for(number))
    }

    /// How many servers took the place of another one, and came up or may still do so.
    pub(super) fn replaced(&self, records: &Records) -> u32 {
        let all = self.servers(records);
        let is_later = |one: &&Member<'_>| {
            !one.is_first && (one.server.started_at.is_some() || !one.is_gone())
        };
        u32::try_from(all.iter().filter(is_later).count()).unwrap_or(u32::MAX)
    }
}
