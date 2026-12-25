//! The jobs as every screen and every `--json` shows them.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
};

use anyrig_base::files;
use anyrig_store::Records;
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, server::EndedHow, words::clean};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    job::{Job, JobState},
    table::Save,
    ways::Jobs,
};

/// How old the last look at a running job may be before a screen says so.
const OLD: SignedDuration = SignedDuration::from_mins(2);

/// All jobs of a list.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct JobList {
    #[schemars(with = "String")]
    pub asked_at: Timestamp,
    pub jobs: Vec<JobLine>,
    /// Rows that cannot be read. Such a job may still run.
    pub damaged: Vec<Refusal>,
}

/// One job, in the words of a list.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct JobLine {
    pub id: String,
    pub name: String,
    pub project: Option<String>,
    pub state: JobState,
    /// The same for a person, with the reason beside it.
    pub state_words: String,
    /// The server that it runs on, or the last one.
    pub server: Option<String>,
    pub server_name: Option<String>,
    /// How many servers it had.
    pub servers: usize,
    #[schemars(with = "Option<String>")]
    pub started_at: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub ended_at: Option<Timestamp>,
    pub seconds: Option<i64>,
    pub exit_code: Option<i32>,
    pub last_line: String,
    /// Whether all of its output is here.
    pub is_whole: bool,
    /// When anyrig last heard of it.
    #[schemars(with = "Option<String>")]
    pub seen_at: Option<Timestamp>,
    /// Whether what stands here is too old to trust.
    pub is_old: bool,
    pub is_open: bool,
    /// Whether this computer may stop it.
    pub is_ours: bool,
    pub problem: Option<Refusal>,
}

/// One job with everything that is known about it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct JobShown {
    pub line: JobLine,
    pub job: Job,
    pub saves: Vec<Save>,
    /// Its two streams on each of its servers, in files here.
    pub output: Vec<[String; 2]>,
    /// The servers that it lost and why, oldest first.
    pub lost: Vec<LostServer>,
    /// What all its servers cost so far, by anyrig's own count. Nothing when it cannot be told for one of them.
    pub cost_so_far: Option<Usd>,
    /// When its server ends by itself. What is not here by then is lost.
    #[schemars(with = "Option<String>")]
    pub server_ends_at: Option<Timestamp>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LostServer {
    pub id: String,
    pub name: Option<String>,
    pub ended_how: Option<EndedHow>,
}

impl Jobs {
    /// What is known here, without asking any server.
    pub fn view(&self, only_open: bool) -> Result<JobList, Refusal> {
        let listed = self.list(only_open)?;
        let names = Names::of(&self.store.list(false)?);
        let mut jobs: Vec<_> = listed
            .sound
            .iter()
            .map(|job| self.line(job, &names))
            .collect();
        jobs.reverse();
        let damaged = listed.damaged.iter();
        Ok(JobList {
            asked_at: self.now(),
            jobs,
            damaged: damaged
                .filter(|one| one.is_open || !only_open)
                .map(crate::DamagedJob::refusal)
                .collect(),
        })
    }

    pub fn show(&self, id: &RecordId) -> Result<JobShown, Refusal> {
        let job = self.get(id)?;
        let records = self.store.list(false)?;
        let names = Names::of(&records);
        let servers: Vec<_> = job.servers().cloned().collect();
        let on = records
            .sound
            .iter()
            .find(|one| Some(&one.id) == job.server.as_ref());
        let on = on.filter(|one| one.is_open()).and_then(|one| one.server());
        let lost = job.before.iter().map(|id| LostServer {
            id: id.to_string(),
            name: names.0.get(id).map(|(name, _)| name.clone()),
            ended_how: names.0.get(id).and_then(|(_, how)| *how),
        });
        let files = self.output_files(&job).into_iter();
        Ok(JobShown {
            line: self.line(&job, &names),
            lost: lost.collect(),
            cost_so_far: self.cost_of(&servers).ok(),
            server_ends_at: on.map(|server| server.reserved_end),
            saves: self.saves(id)?,
            output: files
                .map(|both| both.map(|file| file.display().to_string()))
                .collect(),
            job,
        })
    }

    fn line(&self, job: &Job, names: &Names) -> JobLine {
        let now = self.now();
        let server = job.server.as_ref().or(job.before.last());
        let is_old = !job.state.is_over()
            && job
                .seen_at
                .is_none_or(|seen_at| now.duration_since(seen_at) > OLD);
        JobLine {
            id: job.id.to_string(),
            name: job.name.clone(),
            project: job.project.as_deref().map(clean),
            state: job.state,
            state_words: words(job),
            server: server.map(ToString::to_string),
            server_name: server.and_then(|id| Some(names.0.get(id)?.0.clone())),
            servers: job.servers().count(),
            started_at: job.started_at,
            ended_at: job.ended_at,
            seconds: job.took(now).map(|took| took.as_secs()),
            exit_code: job.exit_code,
            last_line: job.last_line.clone(),
            is_whole: job.is_whole,
            seen_at: job.seen_at,
            is_old,
            is_open: job.is_open(),
            is_ours: job.owner == self.node,
            problem: job.problem.clone(),
        }
    }
}

/// Such as "ended with 0" or "lost: the server started again while it ran".
fn words(job: &Job) -> String {
    let word = job.state.word();
    match (job.state, job.exit_code, &job.why) {
        (JobState::Ended, Some(code), _) => format!("{word} with {code}"),
        (JobState::Ended, None, Some(why)) => format!("{word}: {why}"),
        (JobState::Lost | JobState::OutOfMoney | JobState::OutOfTime, _, Some(why)) => {
            format!("{word}: {}", clean(why))
        }
        _ => word.to_owned(),
    }
}

/// The name of each server, and how it ended.
struct Names(BTreeMap<RecordId, (String, Option<EndedHow>)>);

impl Names {
    fn of(records: &Records) -> Self {
        let servers = records.sound.iter().filter_map(|record| {
            let server = record.server()?;
            let its = (clean(&record.name), server.taking.ended_how);
            Some((record.id.clone(), its))
        });
        Self(servers.collect())
    }
}

/// The end of what a job printed, as far as it is here.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Tail {
    pub text: String,
    /// How much is here in all.
    pub bytes: u64,
    /// Whether the text is only the end of it.
    pub is_cut: bool,
}

/// How much of the output one page shows.
const TAIL: u64 = 64 * 1024;

impl Jobs {
    /// The last lines of one stream on the server that the job had last. What a server sends may hold anything,
    /// so signs that steer a screen are taken out.
    pub fn tail(&self, id: &RecordId, is_err: bool) -> Result<Tail, Refusal> {
        let job = self.get(id)?;
        let [out, err] = self.files_on(&job.id, job.before.len());
        let path = if is_err { err } else { out };
        let read = || -> io::Result<(Vec<u8>, u64)> {
            let mut file = match File::open(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
                file => file?,
            };
            let length = file.metadata()?.len();
            file.seek(SeekFrom::Start(length.saturating_sub(TAIL)))?;
            let mut end = Vec::new();
            file.take(TAIL).read_to_end(&mut end)?;
            Ok((end, length))
        };
        let (end, bytes) = read().map_err(|e| files::refusal(&path, "read", &e))?;
        let text = String::from_utf8_lossy(&end);
        let lines: Vec<_> = text.lines().map(clean).collect();
        Ok(Tail {
            text: lines.join("\n"),
            bytes,
            is_cut: bytes > TAIL,
        })
    }
}
