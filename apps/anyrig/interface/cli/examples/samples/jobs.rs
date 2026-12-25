//! Background jobs: one that runs, one that is done, one that failed and one whose server was taken back.

use anyrig_base::files;
use anyrig_jobs::{Came, Job, JobState, Sending, Stream, Wanted};
use anyrig_store::refused;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    own::Process,
    server::{EndedHow, ServerState},
};
use rusqlite::params;

use crate::{
    Samples,
    fleets::json,
    servers::{self, GENERAL, Times, VAST},
};

/// A job on a server of its own, with its times in minutes from now.
struct Alone<'a> {
    name: &'a str,
    project: &'a str,
    command: &'a str,
    machine: usize,
    times: Times,
    state: JobState,
    code: Option<i32>,
    why: Option<&'a str>,
    /// What it printed.
    said: &'a str,
}

const RUNS: &str = "epoch 1 of 8: loss 2.713\nepoch 2 of 8: loss 1.982\nepoch 3 of 8: loss 1.604\n";
const DONE: &str = "read 1284 files\nwrote pack-2026-11.tar\n";
const FAILED: &str = "running 1180 tests\ntest result: FAILED. 1179 passed; 1 failed\n";
const LOST: &str = "searching\n12000 inputs, nothing found\n";

impl Samples<'_> {
    pub(super) fn jobs(&mut self) -> Result<(), Refusal> {
        for alone in [
            Alone {
                name: "train",
                project: "atlas",
                command: "python train.py --epochs 8",
                machine: GENERAL,
                times: Times::open(-66, 174),
                state: JobState::Running,
                code: None,
                why: None,
                said: RUNS,
            },
            Alone {
                name: "pack",
                project: "",
                command: "./pack.sh 2026-11",
                machine: GENERAL,
                times: Times::gone(-1_710, -1_590, -1_655),
                state: JobState::Ended,
                code: Some(0),
                why: None,
                said: DONE,
            },
            Alone {
                name: "all-tests",
                project: "loom",
                command: "cargo test --workspace",
                machine: GENERAL,
                times: Times::gone(-3_300, -3_180, -3_262),
                state: JobState::Ended,
                code: Some(101),
                why: None,
                said: FAILED,
            },
            Alone {
                name: "fuzz",
                project: "loom",
                command: "cargo fuzz run parser",
                machine: VAST,
                times: Times::gone(-4_700, -4_460, -4_611),
                state: JobState::Lost,
                code: None,
                why: Some("its server was taken back while it ran"),
                said: LOST,
            },
        ] {
            self.alone(&alone)?;
        }
        Ok(())
    }

    fn alone(&mut self, alone: &Alone<'_>) -> Result<(), Refusal> {
        let times = alone.times;
        let wanted = servers::Wanted {
            name: alone.name,
            project: alone.project,
            ended_how: match alone.state {
                JobState::Lost => Some(EndedHow::TakenBack),
                _ => Some(EndedHow::ByYou),
            },
            ..servers::Wanted::default()
        };
        let server = self.id(times.started);
        let server = self.rent(server, alone.machine, wanted, times)?;
        let words: Vec<_> = alone.command.split(' ').map(str::to_owned).collect();
        let mut job = self.job(&server, &words, times.started + 3);
        job.project = (!alone.project.is_empty()).then(|| alone.project.to_owned());
        job.state = alone.state;
        job.exit_code = alone.code;
        job.why = alone.why.map(str::to_owned);
        if times.state == ServerState::Gone {
            let ended_at = times.gone.map(|gone| self.at(gone - 2));
            (job.ended_at, job.finished_at, job.seen_at) = (ended_at, ended_at, ended_at);
        }
        if alone.code == Some(0) {
            job.pulls.push(Wanted {
                from: "pack-2026-11.tar".to_owned(),
                to: "~/packs/pack-2026-11.tar".to_owned(),
                is_here: true,
                came: Came::Whole,
                why: None,
            });
        }
        self.put_job(&mut job, alone.said)
    }

    /// A job that runs since then, in minutes from now.
    pub(super) fn job(&mut self, server: &RecordId, command: &[String], started: i64) -> Job {
        let started_at = self.at(started);
        Job {
            version: 1,
            id: self.id(started),
            owner: self.node.clone(),
            name: command
                .iter()
                .take(2)
                .cloned()
                .collect::<Vec<_>>()
                .join(" "),
            project: None,
            server: Some(server.clone()),
            before: Vec::new(),
            command: command.to_vec(),
            folder: Some("~/work".to_owned()),
            runs_in: Some("/home/worker/work".to_owned()),
            sent: None,
            state: JobState::Running,
            created_at: started_at,
            changed_at: started_at,
            started_at: Some(started_at),
            ended_at: None,
            exit_code: None,
            never_began: false,
            why: None,
            process: Some(Process {
                number: 1_207,
                born: "sample".to_owned(),
            }),
            out: Stream::default(),
            err: Stream::default(),
            is_whole: false,
            checked_by: None,
            no_room: None,
            last_line: String::new(),
            pulls: Vec::new(),
            ends_server: false,
            seen_at: Some(self.now),
            clock_off: None,
            problem: None,
            save: None,
            saved: 0,
            saves_until: None,
            saves_end: None,
            results: None,
            sending: Sending::default(),
            again: None,
            is_to_stop: false,
            part_of: None,
            finished_at: None,
        }
    }

    /// Writes it down with what it printed.
    pub(super) fn put_job(&mut self, job: &mut Job, said: &str) -> Result<(), Refusal> {
        let bytes = said.len() as u64;
        job.out = Stream {
            here: bytes,
            there: bytes,
        };
        said.lines()
            .last()
            .unwrap_or_default()
            .clone_into(&mut job.last_line);
        job.is_whole = !job.is_open() && job.state != JobState::Lost;
        job.checked_by = job.is_whole.then(|| "sha-256".to_owned());
        job.changed_at = job.finished_at.unwrap_or(self.now);
        files::private_folder(&self.home.run(&job.id))?;
        files::write_private(&self.home.stdout(&job.id), said.as_bytes())?;
        files::write_private(&self.home.stderr(&job.id), b"")?;
        let row = params![
            job.id.as_str(),
            job.owner.as_str(),
            job.server.as_ref().map(RecordId::as_str),
            job.is_open(),
            job.created_at.as_millisecond(),
            job.changed_at.as_millisecond(),
            json(job)?,
        ];
        let written = self.write.tables().execute(
            "INSERT INTO jobs (id, owner, server, open, created_at, changed_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            row,
        );
        written
            .map(drop)
            .map_err(|e| refused("could not keep a sample", &e))
    }
}
