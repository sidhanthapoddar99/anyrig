//! A job as the tests need it.

use anyrig_access::{JobLook, Standing};
use anyrig_types::{id::RecordId, own::Process};
use jiff::Timestamp;

use crate::{
    job::{Job, JobState, Stream, VERSION},
    sending::Sending,
};

/// An ID that ends in this number.
pub(crate) fn id(number: u8) -> RecordId {
    RecordId::from_parts(1_780_000_000_000, [0, 0, 0, 0, 0, 0, 0, 0, 0, number])
}

pub(crate) fn job() -> Job {
    let now = Timestamp::from_second(1_780_000_000).unwrap();
    Job {
        version: VERSION,
        id: id(1),
        owner: format!("node_{}", "a".repeat(32)).parse().unwrap(),
        name: "train".to_owned(),
        project: None,
        server: Some(id(2)),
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
        never_began: false,
        why: None,
        process: Some(Process {
            number: 7,
            born: "b-1".to_owned(),
        }),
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
        sending: Sending::default(),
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
        process: job.process.clone(),
        started_at: job.started_at,
        folder: None,
        out: 0,
        err: 0,
        last: String::new(),
        saves: Vec::new(),
        saves_until: None,
    }
}
