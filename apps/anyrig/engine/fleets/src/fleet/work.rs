//! The work of a fleet: each free member gets the next task, and what a task leaves comes back here.

use std::{
    collections::BTreeMap,
    fmt::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyrig_access::{Fetch, Host, Picked, Progress, Target};
use anyrig_actions::{Engine, end::together, find};
use anyrig_base::{files, random, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{Body, CopyOutcome, Direction, Record},
};

use crate::{
    fleet::{
        Fleet, Member, WorkKind,
        store::{MOST_TRIES, Task, TaskState, hand_out, put, tasks},
    },
    unit::{self, Is, Item, Secrets},
};

/// How much of a task's output is kept here. All of it stays on the server until that ends.
const OUTPUT: u32 = 256 * 1024;

/// Looks at every task that runs, fetches what ended, and gives free members the next task. It gives the first
/// thing that went wrong. One member that does not answer never stops the others.
pub(super) async fn look(engine: &Engine, fleet: &Fleet) -> Result<Option<Refusal>, Refusal> {
    if fleet.work.kind == WorkKind::None {
        return push_to_all(engine, fleet).await;
    }
    lost(engine, fleet)?;
    let records = engine.store.list(false)?;
    let now = engine.now();
    let members = fleet.members(&records);
    let up: Vec<Member<'_>> = members.into_values().filter(|one| one.works(now)).collect();
    let among: Vec<_> = up.iter().map(|one| one.record.id.clone()).collect();
    let among = &among;
    let work = up.iter().map(|member| async move {
        let result = serve(engine, fleet, member, among).await;
        result.map_err(|why| named(member.record, why))
    });
    let results = together(work.collect()).await;
    Ok(results.into_iter().find_map(Result::err))
}

fn named(record: &Record, why: Refusal) -> Refusal {
    let message = format!("{}: {}", record.name, why.message);
    Refusal::new(why.cause, message, why.fix)
}

/// Without tasks a folder still goes to every member once.
async fn push_to_all(engine: &Engine, fleet: &Fleet) -> Result<Option<Refusal>, Refusal> {
    if fleet.work.push.is_none() {
        return Ok(None);
    }
    let records = engine.store.list(false)?;
    let now = engine.now();
    let members = fleet.members(&records);
    let up = members.values().filter(|one| one.works(now));
    let work = up.map(|member| async move {
        let ready = prepare(&engine.host(member.record), fleet).await;
        ready.map_err(|why| named(member.record, why))
    });
    let results = together(work.collect()).await;
    Ok(results.into_iter().find_map(Result::err))
}

/// The tasks whose server is gone wait again, up to a number of tries. A lost server is no failed task, and
/// never a done one.
fn lost(engine: &Engine, fleet: &Fleet) -> Result<(), Refusal> {
    let records = engine.store.list(false)?;
    let servers = fleet.servers(&records);
    let is_gone = |id: &RecordId| {
        let its = servers.iter().find(|one| one.record.id == *id);
        its.is_some_and(Member::is_gone)
    };
    let now = engine.now();
    let mut cut = Vec::new();
    for mut task in tasks(&engine.store, &fleet.id)? {
        let is_open = task.state == TaskState::Running || (task.state.is_over() && !task.fetched);
        let Some(server) = task.server.clone().filter(|its| is_open && is_gone(its)) else {
            continue;
        };
        let has_all = match &fleet.work.pull {
            Some((_, into)) if task.state == TaskState::Done => {
                has_come(engine, &server, &place(into, task.number))?
            }
            _ => task.state.is_over(),
        };
        if has_all {
            // Its result is known. What it had printed is gone with the server.
            task.fetched = true;
        } else {
            again(&mut task, now);
        }
        cut.push(task);
    }
    if cut.is_empty() {
        return Ok(());
    }
    engine
        .store
        .write(|change| cut.iter().try_for_each(|task| put(change, &fleet.id, task)))
}

/// A task that was cut off and whose end nobody saw, or whose files went with its server.
fn again(task: &mut Task, now: jiff::Timestamp) {
    (task.unit, task.code, task.ended_at) = (None, None, None);
    if task.tries < MOST_TRIES {
        task.state = TaskState::Waiting;
    } else {
        task.state = TaskState::GivenUp;
        task.ended_at = Some(now);
        task.fetched = true;
    }
}

/// Everything that is next for one member.
async fn serve(
    engine: &Engine,
    fleet: &Fleet,
    member: &Member<'_>,
    among: &[RecordId],
) -> Result<(), Refusal> {
    let host = engine.host(member.record);
    let id = &member.record.id;
    let its = || -> Result<Vec<Task>, Refusal> {
        let mut all = tasks(&engine.store, &fleet.id)?;
        all.retain(|task| task.server.as_ref() == Some(id));
        Ok(all)
    };
    let mut is_free = true;
    for (unit, group) in by_unit(its()?) {
        is_free &= follow(engine, fleet, member, &host, &unit, group).await?;
    }
    // What cannot be brought here now is tried again at each look. Its server stays for that, and gets the next
    // task meanwhile.
    let mut held = None;
    for task in its()?
        .iter()
        .filter(|task| task.state.is_over() && !task.fetched)
    {
        match fetch(engine, fleet, &host, task).await {
            Ok(()) => {}
            // Nothing else gets through either.
            Err(why) if why.cause == Cause::NoConnection => return Err(why),
            Err(why) => held = held.or(Some(why)),
        }
    }
    if !is_free {
        return held.map_or(Ok(()), Err);
    }
    // Before anything is handed out, because a task that waits for files would block its place in the queue.
    let folder = prepare(&host, fleet).await?;
    let unit = random::record_id(engine.now())?;
    let share = fleet.work.is_even.then_some(among);
    let new = hand_out(&engine.store, &fleet.id, member.number, id, &unit, share)?;
    if !new.is_empty() {
        begin(&host, fleet, member, &unit, folder.as_deref(), &new).await?;
    } else if held.is_none() && !fleet.work.keeps && !may_get_work(engine, fleet, member)? {
        // Nothing is left for it, so it ends sooner than its own end.
        let server = find::one(engine, id.as_str())?;
        let provider = engine.provider(&server.provider, &server.profile)?;
        engine.life(&*provider).end(id).await?;
    }
    held.map_or(Ok(()), Err)
}

/// Whether this member could still get a task. One that runs elsewhere may come back when its server is lost.
fn may_get_work(engine: &Engine, fleet: &Fleet, member: &Member<'_>) -> Result<bool, Refusal> {
    let all = tasks(&engine.store, &fleet.id)?;
    let own = all.iter().filter(|task| match fleet.work.kind {
        WorkKind::Each => task.member == Some(member.number),
        WorkKind::None | WorkKind::Tasks => task.state == TaskState::Waiting,
    });
    Ok(own.into_iter().any(|task| !task.state.is_over()))
}

/// The tasks that still run or never began, by the work on the server that they are part of.
fn by_unit(all: Vec<Task>) -> Vec<(RecordId, Vec<Task>)> {
    let mut units: BTreeMap<RecordId, Vec<Task>> = BTreeMap::new();
    for task in all {
        if task.state == TaskState::Running
            && let Some(unit) = &task.unit
        {
            units.entry(unit.clone()).or_default().push(task);
        }
    }
    units.into_iter().collect()
}

/// Looks how far a unit is and writes down what ended. It says whether the member is free then.
async fn follow(
    engine: &Engine,
    fleet: &Fleet,
    member: &Member<'_>,
    host: &Host<'_>,
    unit: &RecordId,
    group: Vec<Task>,
) -> Result<bool, Refusal> {
    let seen = unit::look(host, unit).await?;
    if seen.is == Is::NotThere {
        // The program that handed it out stopped before the server had it. Asked twice, it begins once.
        let folder = prepare(host, fleet).await?;
        begin(host, fleet, member, unit, folder.as_deref(), &group).await?;
        return Ok(false);
    }
    let now = engine.now();
    engine.store.write(|change| {
        for mut task in group {
            match seen.codes.get(&task.number) {
                Some(0) => (task.state, task.code) = (TaskState::Done, Some(0)),
                Some(code) => {
                    (task.state, task.code) = (TaskState::Failed, Some(*code));
                    task.failures += 1;
                    if task.failures <= fleet.work.retries {
                        // It ran to its end, so it is no lost try.
                        (task.state, task.unit) = (TaskState::Waiting, None);
                        task.tries = task.tries.saturating_sub(1);
                    }
                }
                None if matches!(seen.is, Is::Running(_)) => continue,
                None => again(&mut task, now),
            }
            task.ended_at = task.state.is_over().then_some(now);
            put(change, &fleet.id, &task)?;
        }
        Ok(())
    })?;
    Ok(!matches!(seen.is, Is::Running(_)))
}

async fn begin(
    host: &Host<'_>,
    fleet: &Fleet,
    member: &Member<'_>,
    unit: &RecordId,
    folder: Option<&str>,
    group: &[Task],
) -> Result<(), Refusal> {
    let var = |name: &str, value: String| (name.to_owned(), value);
    let item = |task: &Task| Item {
        number: task.number,
        words: task.words.clone(),
        vars: vec![
            var("ANYRIG_FLEET", fleet.name.clone()),
            var("ANYRIG_FLEET_NUMBER", member.number.to_string()),
            var("ANYRIG_FLEET_COUNT", fleet.wanted.to_string()),
            var("ANYRIG_TASK", task.number.to_string()),
        ],
    };
    let items: Vec<_> = group.iter().map(item).collect();
    unit::begin(host, unit, folder, &items, Secrets::None).await
}

/// Brings the files of the fleet to a member that does not have them yet, and gives the folder there.
async fn prepare(host: &Host<'_>, fleet: &Fleet) -> Result<Option<String>, Refusal> {
    let there = host.work_folder().await;
    let Some(from) = &fleet.work.push else {
        return there;
    };
    if let Ok(Some(folder)) = there {
        return Ok(Some(folder));
    }
    // Never pushed, or a push that broke off. A new one takes the place of what is left of it.
    let picked = Picked::of(&PathBuf::from(from))?;
    let target = Target {
        folder: None,
        overwrites: false,
    };
    let (progress, asked) = (Arc::new(Progress::default()), Asked::default());
    let pushed = host.push(&picked, target, &progress, &asked).await?;
    Ok(Some(pushed.to))
}

/// Where the files of a task go here.
pub(super) fn place(into: &str, task: u32) -> PathBuf {
    Path::new(into).join(task.to_string())
}

/// Whether what stands in this place came from this server. A look may have stopped before it could write that
/// down, and only the record of the copy tells it from something else of the same name.
fn has_come(engine: &Engine, server: &RecordId, place: &Path) -> Result<bool, Refusal> {
    let Ok(real) = place.canonicalize() else {
        return Ok(false);
    };
    // A pull begins only where nothing stands, so whatever is there after it came with it.
    let is_empty = std::fs::read_dir(&real).is_ok_and(|mut all| all.next().is_none());
    let copies = engine.store.copies()?.sound;
    Ok(copies.iter().any(|record| match &record.body {
        Body::Copy(copy) => {
            let is_it = copy.server == *server
                && copy.direction == Direction::Pull
                && Path::new(&copy.to) == real;
            is_it
                && match copy.outcome {
                    Some(CopyOutcome::Whole) => true,
                    Some(CopyOutcome::BrokenOff) => false,
                    Some(CopyOutcome::NotKnown) | None => !is_empty,
                }
        }
        _ => false,
    }))
}

/// Brings the output of a task here, and the files that were asked for. A task that left no such files has not
/// done what was asked, so it counts as failed.
async fn fetch(
    engine: &Engine,
    fleet: &Fleet,
    host: &Host<'_>,
    task: &Task,
) -> Result<(), Refusal> {
    let mut task = task.clone();
    let mut text = match &task.unit {
        Some(unit) => unit::output(host, unit, task.number, OUTPUT).await?,
        None => String::new(),
    };
    keep_output(engine, fleet, &task, &text)?;
    if let Some((from, into)) = &fleet.work.pull
        && task.state == TaskState::Done
    {
        let to = place(into, task.number);
        if !has_come(engine, &host.record.id, &to)? {
            std::fs::create_dir_all(into)
                .map_err(|e| files::refusal(Path::new(into), "made", &e))?;
            let fetch = Fetch {
                from: from.as_ref(),
                to: Some(&to),
            };
            let (progress, asked) = (Arc::new(Progress::default()), Asked::default());
            match host.pull(fetch, &progress, &asked).await {
                Ok(_) => {}
                // The command is over, so it will not be there at the next look either.
                Err(why) if why.cause == Cause::NoFolder => {
                    task.state = TaskState::Failed;
                    let _ = write!(text, "\nanyrig: no files came back. {}\n", why.message);
                    keep_output(engine, fleet, &task, &text)?;
                }
                Err(why) => return Err(why),
            }
        }
    }
    task.fetched = true;
    engine.store.write(|change| put(change, &fleet.id, &task))
}

fn keep_output(engine: &Engine, fleet: &Fleet, task: &Task, text: &str) -> Result<(), Refusal> {
    let folder = fleet.folder_here(engine);
    // Making both keeps the outer one private too.
    folder.parent().map_or(Ok(()), files::private_folder)?;
    files::private_folder(&folder)?;
    files::write_private(
        &folder.join(format!("{}.out", task.number)),
        text.as_bytes(),
    )
}

impl Fleet {
    /// The folder of this home that holds what the tasks printed.
    pub(crate) fn folder_here(&self, engine: &Engine) -> PathBuf {
        engine.home.fleet(&self.id)
    }
}
