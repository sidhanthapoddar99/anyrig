//! What the servers would say of their background jobs.

use anyrig_jobs::{Job, JobLine, JobShown, JobState, JobsShown, LostServer, Save};
use anyrig_types::{
    cause::{Cause, Refusal},
    server::EndedHow,
};
use jiff::Timestamp;
use serde_json::{Value, json};

use super::{at, record, usd};

/// A job as its record holds it, with what is said here in place of the usual.
fn job(number: u8, name: &str, more: Value) -> Job {
    let mut its = json!({
        "version": 1,
        "id": record(number),
        "owner": format!("node_{}", "a".repeat(32)),
        "name": name,
        "project": "weave",
        "server": record(3),
        "before": [],
        "command": ["sh", "-c", name],
        "folder": null,
        "runs_in": "/home/ubuntu/weave",
        "sent": null,
        "state": "running",
        "created_at": at(-122),
        "changed_at": at(0),
        "started_at": at(-120),
        "ended_at": null,
        "exit_code": null,
        "why": null,
        "process": null,
        "out": {"here": 400, "there": 5000},
        "err": {"here": 0, "there": 0},
        "is_whole": false,
        "checked_by": null,
        "no_room": null,
        "last_line": "epoch 7 of 20",
        "pulls": [],
        "ends_server": true,
        "seen_at": at(0),
        "clock_off": null,
        "problem": null,
        "save": null,
        "saved": 0,
        "saves_until": null,
        "saves_end": null,
        "results": null,
        "again": null,
        "part_of": null,
        "finished_at": null,
    });
    let given = more.as_object().expect("an object").clone();
    its.as_object_mut().expect("an object").extend(given);
    serde_json::from_value(its).expect("a job")
}

fn shown(job: Job, state_words: &str, server_name: Option<&str>) -> JobShown {
    let seconds = |to: Timestamp| job.started_at.map(|from| to.duration_since(from).as_secs());
    let line = JobLine {
        id: job.id.to_string(),
        name: job.name.clone(),
        project: job.project.clone(),
        state: job.state,
        state_words: state_words.to_owned(),
        server: job.server.as_ref().map(ToString::to_string),
        server_name: server_name.map(str::to_owned),
        servers: job.servers().count(),
        started_at: job.started_at,
        ended_at: job.ended_at,
        seconds: seconds(job.ended_at.unwrap_or(at(0))),
        exit_code: job.exit_code,
        last_line: job.last_line.clone(),
        is_whole: job.is_whole,
        seen_at: job.seen_at,
        is_old: false,
        is_open: job.is_open(),
        is_ours: true,
        problem: job.problem.clone(),
    };
    let lost = job.before.iter().map(|id| LostServer {
        id: id.to_string(),
        name: Some("lost-one".to_owned()),
        ended_how: Some(EndedHow::TakenBack),
    });
    JobShown {
        line,
        saves: Vec::new(),
        output: Vec::new(),
        lost: lost.collect(),
        cost_so_far: Some(usd("1.84")),
        server_ends_at: (job.state == JobState::Running).then(|| at(120)),
        job,
    }
}

/// One that went on after its first server was taken back, one that ended badly, and one that got no other server. The
/// words of the second try to change the colours of the terminal.
pub(crate) fn jobs() -> JobsShown {
    let again = job(
        61,
        "train",
        json!({"before": [record(8)], "saved": 4, "saves_until": at(115)}),
    );
    let mut again = shown(again, "running", Some("loom-spot"));
    again.saves.push(Save {
        number: 5,
        place: "a".to_owned(),
        server: record(3).to_string(),
        made_at: at(-5),
        bytes: 73_400_320,
        state: "whole".to_owned(),
    });
    let bad = json!({
        "state": "ended",
        "ended_at": at(-10),
        "exit_code": 3,
        "is_whole": true,
        "out": {"here": 5000, "there": 5000},
        "last_line": "\u{1b}[31mout of memory\u{202e}",
        "finished_at": at(-8),
    });
    let bad = shown(
        job(62, "\u{1b}]0;mine\u{7}sweep", bad),
        "ended with 3",
        Some("loom-2"),
    );
    let why = "without a server: 3 starts in a row gave none on which it ran, so no other one is tried. The last time: \
               The provider has none of this type left";
    let none = json!({
        "state": "no-server",
        "server": null,
        "before": [record(8)],
        "why": why,
        "finished_at": at(-1),
    });
    JobsShown {
        jobs: vec![again, bad, shown(job(63, "render", none), why, None)],
        damaged: vec![Refusal::new(
            Cause::RecordDamaged,
            "Job rec_01m3250v004w1gf34w1gf34w1g cannot be read: it is of a newer version",
            "Update anyrig: anyrig update",
        )],
    }
}
