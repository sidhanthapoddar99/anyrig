//! The work of a fleet: each free member gets the next task as a background job, and what a job came to is taken over
//! from its record.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyrig_access::{Host, Picked, Progress, Stands, Target};
use anyrig_actions::Engine;
use anyrig_base::{random, steps, stop::Asked, together::together};
use anyrig_jobs::{Begin, Jobs, PartOf, Tending};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
};

use crate::fleet::{
    Fleet, Member, WorkKind,
    pieces::{self, Again, Task, TaskState, hand_out},
};

/// Takes over what became of every task, and gives free members the next one. It gives the first thing that went
/// wrong. One member that does not answer never stops the others.
pub(super) async fn look(
    engine: &Engine,
    fleet: &Fleet,
    asked: &Asked,
) -> Result<Option<Refusal>, Refusal> {
    let is_past = engine.now() >= fleet.end;
    let heard = hear(engine, fleet, asked).await?;
    if is_past || asked.times() > 0 {
        return Ok(heard);
    }
    let records = engine.store.list(false)?;
    let now = engine.now();
    let members = fleet.members(&records);
    let up = members.values().filter(|one| one.works(now));
    let work = up.map(|member| async move {
        let result = serve(engine, fleet, member).await;
        result.map_err(|why| named(member.record, why))
    });
    let results = together(work.collect()).await;
    Ok(heard.or_else(|| results.into_iter().find_map(Result::err)))
}

fn named(record: &Record, why: Refusal) -> Refusal {
    let message = format!("{}: {}", record.name, why.message);
    Refusal { message, ..why }
}

/// Takes over what the jobs of the open tasks came to. The tasks of one server come one after another.
async fn hear(engine: &Engine, fleet: &Fleet, asked: &Asked) -> Result<Option<Refusal>, Refusal> {
    let records = engine.store.list(false)?;
    let mut tasks = pieces::tasks(&engine.store, &fleet.id)?;
    tasks.retain(Task::is_open);
    let on_each = fleet.servers(&records).into_iter().map(|member| {
        let its = tasks.iter();
        let its = its.filter(|task| task.server.as_ref() == Some(&member.record.id));
        let its: Vec<_> = its.cloned().collect();
        async move {
            let mut wrong = None;
            for task in its {
                match hear_one(engine, fleet, &member, task, asked).await {
                    Ok(None) => {}
                    Ok(Some(why)) => wrong = wrong.or(Some(named(member.record, why))),
                    Err(why) => return Err(why),
                }
            }
            Ok(wrong)
        }
    });
    let all = together(on_each.collect()).await;
    let all: Vec<_> = all.into_iter().collect::<Result<_, Refusal>>()?;
    Ok(all.into_iter().flatten().next())
}

async fn hear_one(
    engine: &Engine,
    fleet: &Fleet,
    member: &Member<'_>,
    mut task: Task,
    asked: &Asked,
) -> Result<Option<Refusal>, Refusal> {
    let jobs = Jobs::of(engine);
    let Some(id) = task.job.clone() else {
        return Err(Refusal::internal("A task runs and has no job"));
    };
    let job = match jobs.get(&id) {
        Err(why) if why.cause == Cause::NotFound => {
            // The program that took the task stopped before it wrote the job down, so nobody ever asked the server for
            // it. It begins now, and under the same ID, so there is never a second one.
            if member.works(engine.now()) {
                return Ok(begin(engine, fleet, member, &task).await.err());
            }
            if member.is_gone() {
                task.never_began("its server went before it began", engine.now());
                pieces::keep(&engine.store, &fleet.id, &task)?;
            }
            return Ok(None);
        }
        Err(why) => return Err(why),
        Ok(_) => jobs.tend(&id, Tending::default(), asked).await?,
    };
    let before = task.clone();
    task.hears(&job, fleet.work.again(), engine.now());
    if task != before {
        pieces::keep(&engine.store, &fleet.id, &task)?;
        steps::reached("fleet.task-heard");
    }
    Ok(job.problem)
}

/// Everything that is next for one member that has no task.
async fn serve(engine: &Engine, fleet: &Fleet, member: &Member<'_>) -> Result<(), Refusal> {
    let id = &member.record.id;
    let mut tasks = pieces::tasks(&engine.store, &fleet.id)?;
    let waits = tasks.iter().any(|task| task.waits_for(member.group.number));
    tasks.retain(|task| task.server.as_ref() == Some(id) && task.is_open());
    if tasks.iter().any(|task| task.state == TaskState::Running) {
        return Ok(());
    }
    if waits || fleet.work.kind == WorkKind::None {
        // Before anything is taken, because a task that waits for files would block its place in the queue.
        prepare(&engine.host(member.record), fleet).await?;
    }
    if waits {
        let job = random::record_id(engine.now())?;
        let taken = hand_out(&engine.store, &fleet.id, (member.group.number, id), &job)?;
        steps::reached("fleet.task-taken");
        return match taken {
            Some(task) => begin(engine, fleet, member, &task).await,
            None => Ok(()),
        };
    }
    // A result that is only there keeps its server until the fleet's end.
    let is_through = fleet.work.kind != WorkKind::None && tasks.is_empty();
    if is_through && !fleet.work.keeps && !fleet.is_extended(member) {
        Jobs::of(engine).end_server(member.record).await?;
    }
    Ok(())
}

async fn begin(
    engine: &Engine,
    fleet: &Fleet,
    member: &Member<'_>,
    task: &Task,
) -> Result<(), Refusal> {
    let jobs = Jobs::of(engine);
    let var = |name: &str, value: String| format!("{name}={value}").into();
    let mut command = vec![
        "env".into(),
        var("ANYRIG_FLEET", fleet.name.clone()),
        var("ANYRIG_FLEET_NUMBER", member.group.number.to_string()),
        var("ANYRIG_FLEET_COUNT", fleet.wanted.to_string()),
        var("ANYRIG_TASK", task.number.to_string()),
    ];
    command.extend(task.words.iter().map(Into::into));
    let mut pulls = Vec::new();
    if let Some((from, into)) = &fleet.work.pull {
        let folder = place(into, task.number, task.tries + task.failures);
        // It keeps the name that it has on the server. What has none there is the folder itself.
        let name = Path::new(from).file_name().filter(|name| *name != "~");
        let to = name.map_or_else(|| folder.clone(), |name| folder.join(name));
        let around = to.parent().unwrap_or(&folder);
        std::fs::create_dir_all(around)
            .map_err(|e| anyrig_base::files::refusal(around, "made", &e))?;
        pulls.push((from.clone(), to.to_string_lossy().into_owned()));
    }
    let wanted = Begin {
        id: task.job.clone(),
        name: Some(format!("{} task {}", fleet.name, task.number)),
        command,
        pulls,
        part_of: Some(PartOf {
            kind: "fleet".to_owned(),
            id: fleet.id.to_string(),
        }),
        ..Begin::default()
    };
    match jobs.begin(member.record, &wanted).await {
        Ok(_) => Ok(()),
        // Its job may run, and its record says so. The next look finds out.
        Err(why) if Jobs::may_run(&why) => Err(why),
        Err(why) => {
            let mut task = task.clone();
            task.never_began(&why.message, engine.now());
            pieces::keep(&engine.store, &fleet.id, &task)?;
            Err(why)
        }
    }
}

/// Brings the folder of the fleet to a member that does not have it yet.
async fn prepare(host: &Host<'_>, fleet: &Fleet) -> Result<(), Refusal> {
    let Some(from) = &fleet.work.push else {
        return Ok(());
    };
    if matches!(host.stands().await, Ok(Stands::In(_))) {
        return Ok(());
    }
    // Never pushed, or a push that broke off. A new one takes the place of what is left of it.
    let picked = Picked::of(Path::new(from))?;
    let target = Target {
        folder: None,
        overwrites: false,
    };
    let (progress, asked) = (Arc::new(Progress::default()), Asked::default());
    host.push(&picked, target, &progress, &asked).await?;
    Ok(())
}

/// The folder here for the files of a task. Another try gets a folder of its own, because a pull writes over nothing.
pub(super) fn place(into: &str, task: u32, attempt: u32) -> PathBuf {
    let into = Path::new(into);
    if attempt <= 1 {
        into.join(task.to_string())
    } else {
        into.join(format!("{task}-try-{attempt}"))
    }
}

impl super::Work {
    const fn again(&self) -> Again {
        Again {
            retries: self.retries,
            repeats_lost: self.repeats_lost,
        }
    }
}

impl Fleet {
    /// Whether a person moved the end of this one member behind the end of the fleet. Then it is theirs to end.
    pub(super) fn is_extended(&self, member: &Member<'_>) -> bool {
        let end = member.server.proved_end;
        end.is_some_and(|end| end.duration_since(self.end) > anyrig_types::server::LATE)
    }
}
