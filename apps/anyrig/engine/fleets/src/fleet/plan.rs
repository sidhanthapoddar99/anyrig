//! What a fleet would be, and its beginning.

use std::path::{Path, PathBuf};

use anyrig_access::Picked;
use anyrig_actions::{Engine, frame::Tries, start::Rental};
use anyrig_base::{random, steps};
use anyrig_lifecycle::Size;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    words::count,
};

use crate::{
    Looked,
    fleet::{
        Fleet, FleetState, Work, WorkKind,
        pieces::{Task, put},
        work::place,
    },
    table,
};

/// What somebody asks for. The kind of server was chosen and looked at by the way that every start goes.
#[derive(Clone, Debug)]
pub struct Wanted {
    pub name: String,
    pub looked: Looked,
    /// The most that an hour of a later server may cost, when that is another price than the one of the first.
    pub most_per_hour: Option<Usd>,
    pub size: Size,
    /// It has no default, because a fleet may start servers while nobody looks.
    pub max_usd: Usd,
    pub replaces: u32,
    pub work: Work,
    /// The command, for work that has one.
    pub command: Vec<String>,
    /// One line for each task, when the work is a list of them.
    pub tasks: Vec<String>,
}

/// What it comes to, before anybody agrees.
#[derive(Clone, Debug)]
pub struct Plan {
    pub fleet: Fleet,
    pub tasks: Vec<Task>,
    /// The first servers, with the caps and the quotas as they are now.
    pub first: Rental,
}

fn usage(what: impl Into<String>, fix: impl Into<String>) -> Refusal {
    Refusal::new(Cause::Usage, what, fix)
}

/// Works out what the fleet would be, and refuses what could never work. It writes nothing and asks no provider.
pub fn plan(engine: &Engine, wanted: &Wanted) -> Result<Plan, Refusal> {
    wanted.size.check()?;
    let tasks = tasks(wanted)?;
    if let Some(folder) = &wanted.work.push {
        // Looked at now, because nobody may be there when the members are up.
        Picked::of(Path::new(folder))?;
    }
    if let Some((_, into)) = &wanted.work.pull {
        is_free(into, &tasks)?;
    }
    let most_first = wanted.looked.most()?;
    if most_first > wanted.max_usd {
        return Err(Refusal::new(
            Cause::CapReached,
            format!(
                "{} could cost {} until their end, and the limit is {}",
                count(wanted.size.count as usize, "server"),
                most_first,
                wanted.max_usd
            ),
            "Ask for fewer servers, a shorter time or a cheaper type, or raise the limit",
        ));
    }
    let looked = &wanted.looked;
    let mut agreed = looked.agreed.clone();
    agreed.frame.most_per_hour = wanted.most_per_hour.or(agreed.frame.most_per_hour);
    // The label that every tool reads. The fleet itself never trusts it.
    let label = agreed.labels.entry("fleet".to_owned());
    label.or_insert_with(|| wanted.name.clone());
    let now = engine.now();
    let fleet = Fleet {
        id: random::record_id(now)?,
        name: wanted.name.clone(),
        agreed,
        first: looked.first.clone(),
        reason: looked.reason.clone(),
        most_first,
        wanted: wanted.size.count,
        at_least: wanted.size.at_least,
        time: looked.time,
        end: now
            .checked_add(looked.time)
            .map_err(|_| usage("That time is too long", "Give fewer hours"))?,
        max_usd: wanted.max_usd,
        replaces: wanted.replaces,
        tries: Tries::default(),
        state: FleetState::Starting,
        why: None,
        not_ended: None,
        work: wanted.work.clone(),
        created_at: now,
        changed_at: now,
    };
    Ok(Plan {
        fleet,
        tasks,
        first: looked.plan.clone(),
    })
}

/// Refuses a folder that holds something under the number of a task already. It would look like what this fleet
/// brought, and a pull writes over nothing.
fn is_free(into: &str, tasks: &[Task]) -> Result<(), Refusal> {
    let mut places = tasks.iter().map(|task| place(into, task.number, 1));
    let taken: Option<PathBuf> = places.find(|place| place.symlink_metadata().is_ok());
    let Some(taken) = taken else {
        return Ok(());
    };
    Err(Refusal::new(
        Cause::InTheWay,
        format!(
            "{} is there already, and the files of a task would go there",
            taken.display()
        ),
        "Name a new folder with --into, or move the old one away",
    ))
}

/// The tasks that the work comes to.
fn tasks(wanted: &Wanted) -> Result<Vec<Task>, Refusal> {
    let command = &wanted.command;
    // The names of what a task finds in its environment stand before the program, and one with such a sign would be
    // read as one more of them.
    let has_program = command
        .first()
        .is_some_and(|name| !name.is_empty() && !name.starts_with('-') && !name.contains('='));
    match wanted.work.kind {
        WorkKind::None if command.is_empty() => {
            if wanted.work.pull.is_some() {
                return Err(usage(
                    "Files come back after a task, and this fleet has none",
                    "Give the work with --each or --tasks, or fetch the files with anyrig pull",
                ));
            }
            Ok(Vec::new())
        }
        WorkKind::None => Err(usage(
            "There is a command, and nobody said how the servers share it",
            "Add --each to run it once on every server, or --tasks FILE to run it once for each line",
        )),
        _ if !has_program => Err(usage(
            "No program was named to run on the servers",
            "Give it behind two dashes, such as: anyrig fleets start bench --each -- ./bench.sh",
        )),
        WorkKind::Each => Ok((1..=wanted.size.count)
            .map(|number| Task::new(number, command.clone(), Some(number)))
            .collect()),
        WorkKind::Tasks => {
            if wanted.tasks.is_empty() {
                return Err(usage(
                    "The file with the tasks has no line",
                    "Write one task on each line",
                ));
            }
            let words = |line: &String| [command.clone(), vec![line.clone()]].concat();
            Ok((1..)
                .zip(&wanted.tasks)
                .map(|(number, line)| Task::new(number, words(line), None))
                .collect())
        }
    }
}

/// Writes the fleet down. From here on the person's yes stands in its record, and [`look`](super::look) starts
/// the members. A program that stops in between leaves a fleet that the next look goes on with.
pub fn begin(engine: &Engine, plan: &Plan) -> Result<Fleet, Refusal> {
    let mut fleet = plan.fleet.clone();
    if let Some(folder) = &fleet.work.push {
        fleet.agreed.may_send(engine, Path::new(folder))?;
    }
    // The answer to the question may have taken a while, and the time counts from now.
    let now = engine.now();
    (fleet.created_at, fleet.changed_at) = (now, now);
    fleet.end = now
        .checked_add(fleet.time)
        .map_err(|_| usage("That time is too long", "Give fewer hours"))?;
    engine.store.write(|change| {
        table::put(change, &fleet)?;
        let mut tasks = plan.tasks.iter();
        tasks.try_for_each(|task| put(change, &fleet.id, task))
    })?;
    steps::reached("fleet.recorded");
    Ok(fleet)
}
