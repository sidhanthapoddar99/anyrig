//! A job as the tests need it.

use anyrig_access::{JobLook, Standing};
use jiff::Timestamp;

use crate::job::{Job, JobState, Stream, VERSION};

pub(crate) fn job() -> Job {
    let now = Timestamp::from_second(1_780_000_000).unwrap();
    Job {
        version: VERSION,
        id: "01JGFJJZ00000000000000000A".parse().unwrap(),
        owner: "0123456789abcdef0123456789abcdef".parse().unwrap(),
        name: "train".to_owned(),
        project: None,
        server: Some("01JGFJJZ00000000000000000B".parse().unwrap()),
        before: Vec::new(),
        command: vec!["train".to_owned()],
        folder: None,
        runs_in: None,
        sent: None,
        state: JobState::Running,
        created_at: now,
        changed_at: now,
        started_at: Some(now),
        ended_at: None,
        exit_code: None,
        why: None,
        process: Some(7),
        out: Stream::default(),
        err: Stream::default(),
        is_whole: false,
        checked_by: None,
        no_room: None,
        last_line: String::new(),
        pulls: Vec::new(),
        ends_server: false,
        seen_at: Some(now),
        clock_off: None,
        problem: None,
        save: None,
        saved: 0,
        saves_until: None,
        saves_end: None,
        results: None,
        again: None,
        is_to_stop: false,
        part_of: None,
        finished_at: None,
    }
}

pub(crate) fn look(job: &Job, standing: Standing) -> JobLook {
    JobLook {
        id: job.id.clone(),
        standing,
        process: job.process,
        started_at: job.started_at,
        folder: None,
        out: 0,
        err: 0,
        last: String::new(),
        saves: Vec::new(),
        saves_until: None,
    }
}
