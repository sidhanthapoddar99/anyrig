//! What a job is asked for with, and the job that is made of it.

use std::ffi::OsString;

use anyrig_access::{Launch, inside_the_folder};
use anyrig_base::{random, secrets};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    words::clean,
};

use crate::{
    job::{Came, Job, JobState, PartOf, Results, Sent, Stream, VERSION, Wanted},
    plan::{Again, InBucket, SavePlan},
    sending::Sending,
    ways::Jobs,
};

/// How much of a command is its name.
const NAME: usize = 60;

/// What to leave running.
#[derive(Clone, Debug, Default)]
pub struct Begin {
    /// The ID that it gets, when a server is started for it first and has to say whose it is.
    pub id: Option<RecordId>,
    /// What it is called. Without one it is the beginning of its command.
    pub name: Option<String>,
    /// The program and its arguments.
    pub command: Vec<OsString>,
    /// The folder on the server. Without one it is the one of the last push.
    pub folder: Option<String>,
    /// A folder here that goes to the server first.
    pub sends: Option<String>,
    /// What comes back at the end: the path there, and the real path here.
    pub pulls: Vec<(String, String)>,
    /// End the server once everything is here.
    pub ends_server: bool,
    pub save: Option<SavePlan>,
    /// The bucket for the results.
    pub results_to: Option<InBucket>,
    pub again: Option<Again>,
    pub part_of: Option<PartOf>,
}

impl Jobs<'_> {
    /// Checks everything that needs no server, so that nobody pays for one on which the job cannot begin.
    pub fn check(&self, begin: &Begin) -> Result<(), Refusal> {
        words(&begin.command)?;
        Launch::can_send(&begin.command)?;
        if let Some(plan) = &begin.save {
            for path in &plan.paths {
                inside_the_folder(path)?;
            }
        }
        for (from, _) in &begin.pulls {
            if from.chars().any(char::is_control) {
                return Err(usage("A path on the server is no plain text"));
            }
        }
        Ok(())
    }

    pub(crate) fn new_job(&self, record: &Record, begin: &Begin) -> Result<Job, Refusal> {
        self.check(begin)?;
        let now = self.now();
        let command = words(&begin.command)?;
        let wanted = |(from, to): &(String, String)| Wanted {
            from: from.clone(),
            to: to.clone(),
            is_here: false,
            came: Came::NotYet,
            why: None,
        };
        let mut save = begin.save.clone();
        if let Some(plan) = &mut save {
            let paths: Result<_, _> = plan
                .paths
                .iter()
                .map(|one| inside_the_folder(one))
                .collect();
            plan.paths = paths?;
        }
        Ok(Job {
            version: VERSION,
            id: match &begin.id {
                Some(id) => id.clone(),
                None => random::record_id(now)?,
            },
            owner: self.engine.node.clone(),
            name: {
                let name = begin.name.clone();
                let name = name.unwrap_or_else(|| secrets::hide(&command).join(" "));
                clean(&name).chars().take(NAME).collect()
            },
            project: record.project.clone(),
            server: Some(record.id.clone()),
            before: Vec::new(),
            command,
            folder: begin.folder.clone(),
            runs_in: None,
            sent: begin.sends.clone().map(|from| Sent {
                from,
                to: String::new(),
            }),
            state: JobState::Starting,
            created_at: now,
            changed_at: now,
            started_at: None,
            ended_at: None,
            exit_code: None,
            never_began: false,
            why: None,
            process: None,
            out: Stream::default(),
            err: Stream::default(),
            is_whole: false,
            checked_by: None,
            no_room: None,
            last_line: String::new(),
            pulls: begin.pulls.iter().map(wanted).collect(),
            ends_server: begin.ends_server,
            seen_at: None,
            clock_off: None,
            problem: None,
            save,
            saved: 0,
            saves_until: None,
            saves_end: None,
            results: begin.results_to.clone().map(|bucket| Results {
                bucket,
                are_there: false,
            }),
            sending: Sending::default(),
            again: begin.again.clone(),
            is_to_stop: false,
            part_of: begin.part_of.clone(),
            finished_at: None,
        })
    }
}

/// The words of a command as text. A job is kept as JSON and may be begun again on another server, so a word
/// that is no text could not come back the same.
fn words(command: &[OsString]) -> Result<Vec<String>, Refusal> {
    if command.is_empty() {
        return Err(usage("No command was given"));
    }
    let word = |word: &OsString| word.to_str().map(str::to_owned);
    let all: Option<Vec<_>> = command.iter().map(word).collect();
    all.ok_or_else(|| usage("A word of the command is no plain text"))
}

fn usage(why: &str) -> Refusal {
    Refusal::new(
        Cause::Usage,
        why,
        "See what a background job takes: anyrig jobs start --help",
    )
}
