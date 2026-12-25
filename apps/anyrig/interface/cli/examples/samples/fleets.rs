//! A fleet that works, one whose work is done, and a pool with servers that wait.

use std::collections::BTreeMap;

use anyrig_actions::{
    choose::{Kind, Pays},
    frame::{Frame, Tries},
    start::How,
};
use anyrig_fleets::{
    Agreed,
    fleet::{Fleet, FleetState, Task, TaskState, Work, WorkKind},
    pool::{Pool, PoolState},
};
use anyrig_jobs::{JobState, PartOf};
use anyrig_store::refused;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    server::{EndedHow, Group},
};
use jiff::{SignedDuration, Timestamp};
use rusqlite::params;
use serde::Serialize;

use crate::{
    Samples,
    servers::{self, GENERAL, MACHINES, SMALL, Times, Wanted},
};

/// What a fleet, a pool and a model have in the columns beside their JSON.
pub(super) struct Row<'a> {
    pub(super) id: &'a RecordId,
    pub(super) kind: &'a str,
    pub(super) name: &'a str,
    pub(super) is_open: bool,
    pub(super) changed_at: Timestamp,
    /// The limit over all of its servers, and since when it counts.
    pub(super) limit: Option<(Usd, Option<Timestamp>)>,
}

/// A fleet and where it stands, in minutes from now.
struct Many<'a> {
    name: &'a str,
    description: &'a str,
    project: &'a str,
    wanted: u32,
    times: Times,
    /// The command of each task, without its number.
    task: &'a str,
    states: &'a [TaskState],
    most: &'a str,
}

fn wrong(error: &rusqlite::Error) -> Refusal {
    refused("could not keep a sample", error)
}

/// What somebody said yes to.
pub(super) fn agreed(description: &str, project: &str, machine: usize) -> Agreed {
    let kind = kind(machine);
    Agreed {
        description: description.to_owned(),
        project: (!project.is_empty()).then(|| project.to_owned()),
        project_file: None,
        labels: BTreeMap::new(),
        paid: How::OnDemand,
        from: None,
        traffic_out_gib: None,
        frame: Frame {
            need: None,
            server_type: Some(kind.server_type),
            region: Some(kind.region),
            near: None,
            pays: vec![kind.pays],
            is_named: true,
            most_per_hour: Some(servers::price_of(machine)),
        },
    }
}

pub(super) fn kind(machine: usize) -> Kind {
    let (_, provider, profile, region, server_type, _) = MACHINES[machine];
    Kind {
        pays: Pays {
            provider: provider.to_owned(),
            profile: profile.to_owned(),
        },
        region: region.to_owned(),
        server_type: server_type.to_owned(),
        paid: How::OnDemand,
    }
}

impl Samples<'_> {
    pub(super) fn fleets(&mut self) -> Result<(), Refusal> {
        use TaskState::{Done, Failed, Running, Waiting};
        self.fleet(&Many {
            name: "tiles",
            description: "Every tile of the winter map",
            project: "atlas",
            wanted: 4,
            times: Times::open(-74, 106),
            task: "./render --tile",
            states: &[
                Done, Done, Failed, Done, Done, Done, Running, Running, Running, Waiting, Waiting,
                Waiting,
            ],
            most: "9",
        })?;
        self.fleet(&Many {
            name: "nightly",
            description: "The long tests of the night",
            project: "loom",
            wanted: 2,
            times: Times::gone(-1_560, -1_320, -1_404),
            task: "cargo test --release --package part",
            states: &[Done, Done, Done, Done],
            most: "4",
        })
    }

    fn fleet(&mut self, many: &Many<'_>) -> Result<(), Refusal> {
        let times = many.times;
        let id = self.id(times.started);
        let is_open = times.gone.is_none();
        let most = Usd::parse(many.most).unwrap_or_default();
        let created_at = self.at(times.started);
        let minutes = times.end - times.started;
        let each = servers::cost(SMALL, minutes);
        let fleet = Fleet {
            id: id.clone(),
            name: many.name.to_owned(),
            agreed: agreed(many.description, many.project, SMALL),
            first: kind(SMALL),
            reason: None,
            most_first: (0..many.wanted).fold(Usd::ZERO, |sum, _| {
                Usd::from_micros(sum.micros() + each.micros())
            }),
            wanted: many.wanted,
            at_least: many.wanted,
            time: SignedDuration::from_mins(minutes),
            end: self.at(times.end),
            max_usd: most,
            replaces: if is_open { 2 } else { 0 },
            tries: Tries::default(),
            state: if is_open {
                FleetState::Running
            } else {
                FleetState::Gone
            },
            why: None,
            not_ended: None,
            work: Work {
                kind: WorkKind::Tasks,
                ..Work::default()
            },
            created_at,
            changed_at: self.at(times.changed),
        };
        let row = Row {
            id: &id,
            kind: "fleet",
            name: many.name,
            is_open,
            changed_at: fleet.changed_at,
            limit: Some((most, Some(created_at))),
        };
        self.put_row(&row, &fleet)?;
        let members = self.members(&id, many)?;
        for (at, state) in many.states.iter().enumerate() {
            self.task(&id, many, at, *state, &members)?;
        }
        Ok(())
    }

    /// Its servers. The third one of an open fleet was taken back, and another one took its place.
    fn members(&mut self, fleet: &RecordId, many: &Many<'_>) -> Result<Vec<RecordId>, Refusal> {
        let first = self.id(many.times.started);
        let mut members = Vec::new();
        for number in 1..=many.wanted {
            let id = match number {
                1 => first.clone(),
                _ => self.id(many.times.started),
            };
            let wanted = |key: String| Wanted {
                name: "",
                description: many.description,
                project: many.project,
                key: Some(key),
                group: Some(Group {
                    id: first.clone(),
                    name: many.name.to_owned(),
                    number,
                    asked: many.wanted,
                }),
                ended_how: None,
            };
            let name = format!("{}-{number}", many.name);
            let its = Wanted {
                name: &name,
                ..wanted(format!("fleet:{fleet}:first"))
            };
            let is_lost = number == 3 && many.times.gone.is_none();
            if !is_lost {
                let id = self.rent(id, SMALL, its, many.times)?;
                if many.times.gone.is_some() {
                    self.end_was_asked(&id, many.times.changed)?;
                }
                members.push(id);
                continue;
            }
            let lost = Wanted {
                ended_how: Some(EndedHow::WentEarly),
                ..its
            };
            self.rent(id, SMALL, lost, Times::gone(-74, 106, -41))?;
            let next = Wanted {
                name: &name,
                ..wanted(format!("fleet:{fleet}:{number}:1"))
            };
            let id = self.id(-38);
            members.push(self.rent(id, SMALL, next, Times::open(-38, 106))?);
        }
        Ok(members)
    }

    /// One task, and the background job that it is.
    fn task(
        &mut self,
        fleet: &RecordId,
        many: &Many<'_>,
        at: usize,
        state: TaskState,
        members: &[RecordId],
    ) -> Result<(), Refusal> {
        let number = u32::try_from(at + 1).unwrap_or(u32::MAX);
        let mut words: Vec<_> = many.task.split(' ').map(str::to_owned).collect();
        words.push(number.to_string());
        let mut task = Task {
            number,
            words: words.clone(),
            member: None,
            state,
            server: None,
            job: None,
            tries: 0,
            failures: 0,
            code: None,
            ended_at: None,
            fetched: false,
            why: None,
        };
        if state != TaskState::Waiting {
            let server = &members[at % members.len()];
            // Each server has one after the other.
            let round = i64::try_from(at / members.len()).unwrap_or(0);
            let started = many.times.started + 38 + round * 17;
            let code = i32::from(state == TaskState::Failed);
            let mut job = self.job(server, &words, started);
            job.project = Some(many.project.to_owned());
            job.part_of = Some(PartOf {
                kind: "fleet".to_owned(),
                id: fleet.to_string(),
            });
            if state != TaskState::Running {
                let ended_at = self.at(started + 15);
                job.state = JobState::Ended;
                (job.ended_at, job.exit_code) = (Some(ended_at), Some(code));
                (job.finished_at, job.seen_at) = (Some(ended_at), Some(ended_at));
                (task.ended_at, task.code, task.fetched) = (Some(ended_at), Some(code), true);
            }
            let said = match state {
                TaskState::Failed => "error: this tile has no height data\n",
                TaskState::Running => "drawn 61 of 100 parts\n",
                _ => "done\n",
            };
            self.put_job(&mut job, said)?;
            task.job = Some(job.id);
            task.server = Some(server.clone());
            task.tries = 1;
            task.failures = u32::from(state == TaskState::Failed);
        }
        self.put_task(fleet, &task)
    }

    fn put_task(&self, fleet: &RecordId, task: &Task) -> Result<(), Refusal> {
        let words = json(&task.words)?;
        let row = params![
            fleet.as_str(),
            task.number,
            words,
            task.state.word(),
            task.server.as_ref().map(RecordId::as_str),
            task.job.as_ref().map(RecordId::as_str),
            task.tries,
            task.failures,
            task.code,
            task.ended_at.map(Timestamp::as_millisecond),
            task.fetched,
        ];
        let written = self.write.tables().execute(
            "INSERT INTO fleet_tasks (fleet, number, words, state, server, job, tries, failures, code, ended_at,
                                      fetched)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            row,
        );
        written.map(drop).map_err(|e| wrong(&e))
    }

    fn end_was_asked(&self, server: &RecordId, minutes: i64) -> Result<(), Refusal> {
        let row = params![server.as_str(), self.at(minutes).as_millisecond()];
        let tables = self.write.tables();
        let written = tables.execute("INSERT INTO ends_asked (server, at) VALUES (?1, ?2)", row);
        written.map(drop).map_err(|e| wrong(&e))
    }

    /// The one that is on. The config describes another one, which is off.
    pub(super) fn pools(&mut self) -> Result<(), Refusal> {
        let started = -190;
        let id = self.id(started);
        let settings = anyrig_config::Pool {
            account: Some("main".to_owned()),
            server_type: Some(MACHINES[GENERAL].4.to_owned()),
            ready: 2,
            hours: 3,
            idle: "45m".to_owned(),
            day: Usd::parse("12"),
            ..anyrig_config::Pool::default()
        };
        let pool = Pool {
            id: id.clone(),
            name: "quick".to_owned(),
            settings,
            agreed: agreed("Ready for a quick test", "", GENERAL),
            first: kind(GENERAL),
            price_per_hour: servers::price_of(GENERAL),
            day: Usd::parse("12").unwrap_or_default(),
            end: self.at(started + 7 * 24 * 60),
            agreed_at: self.at(started),
            state: PoolState::On,
            used_at: self.at(-22),
            tries: Tries::default(),
            why: None,
            created_at: self.at(started),
            changed_at: self.at(-22),
        };
        let row = Row {
            id: &id,
            kind: "pool",
            name: "quick",
            is_open: true,
            changed_at: pool.changed_at,
            limit: Some((pool.day, None)),
        };
        self.put_row(&row, &pool)?;
        for (number, name, times) in [
            (1, "review-shell", Times::open(-96, 84)),
            (2, "quick-ready-2", Times::open(-58, 122)),
            (3, "quick-ready-3", Times::open(-21, 159)),
        ] {
            let wanted = Wanted {
                name,
                description: "Ready for a quick test",
                key: Some(format!("pool:{id}:{number}")),
                ..Wanted::default()
            };
            let server = self.id(times.started);
            let server = self.rent(server, GENERAL, wanted, times)?;
            if number == 1 {
                let row = params![server.as_str(), id.as_str(), self.at(-22).as_millisecond()];
                let written = self.write.tables().execute(
                    "INSERT INTO pool_taken (server, pool, at, ends) VALUES (?1, ?2, ?3, 0)",
                    row,
                );
                written.map_err(|e| wrong(&e))?;
            }
        }
        Ok(())
    }

    pub(super) fn put_row(&self, row: &Row<'_>, whole: &impl Serialize) -> Result<(), Refusal> {
        let (most, since) = row.limit.unzip();
        let columns = params![
            row.id.as_str(),
            row.kind,
            row.name,
            row.is_open,
            row.changed_at.as_millisecond(),
            json(whole)?,
            most.map(|_| format!("{}:{}:", row.kind, row.id)),
            most.map(|most| i64::try_from(most.micros()).unwrap_or(i64::MAX)),
            since.flatten().map(Timestamp::as_millisecond),
        ];
        let written = self.write.tables().execute(
            "INSERT INTO fleets (id, kind, name, open, changed_at, body, keys, most, since)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            columns,
        );
        written.map(drop).map_err(|e| wrong(&e))
    }
}

pub(super) fn json(whole: &impl Serialize) -> Result<String, Refusal> {
    serde_json::to_string(whole).map_err(|e| Refusal::internal(format!("A sample is no JSON: {e}")))
}
