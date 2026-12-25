//! `anyrig jobs`: the commands that go on without this computer, what they print, and stopping them.

pub(crate) mod leave;
mod output;
#[cfg(test)]
pub(crate) use output::Printed;
mod saves;
#[cfg(test)]
pub(crate) use saves::SaveList;
mod start;

use std::sync::Arc;

use anyrig_actions::{Engine, given, start::Rented};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_jobs::{JobLine, JobList, JobShown, JobState, Jobs, Tending};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::{Times, bytes, clean, cost, span},
};
use jiff::{SignedDuration, tz::TimeZone};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output},
    signals,
    table::{facts, table},
};

#[derive(Debug, clap::Args)]
#[command(args_conflicts_with_subcommands = true)]
pub(crate) struct JobsArgs {
    #[command(subcommand)]
    command: Option<JobsCommand>,
    /// Also those that are over
    #[arg(long)]
    all: bool,
    /// Ask no server, and only say what is known here
    #[arg(long)]
    known: bool,
}

#[derive(Debug, clap::Subcommand)]
enum JobsCommand {
    /// Rent a server, and leave a command running on it. It shows the price first, and asks
    Start(Box<start::Start>),
    /// Everything that is known about one job
    Show(One),
    /// Print what a job has printed so far
    Output(output::Show),
    /// Wait until a job has ended and all of it is here. It ends with the job's own exit code
    Wait(One),
    /// End a job on its server, with everything that it started
    Stop(One),
    /// List the saves of a job, and where they are
    Saves(One),
    /// Bring a save of a job here, or its results, into a new folder
    Fetch(saves::Fetch),
    /// Delete the saves of a job that is over
    DeleteSaves(One),
}

#[derive(Debug, clap::Args)]
struct One {
    /// The job, by its ID or by how that begins
    #[arg(value_name = "JOB", value_parser = given::word)]
    job: String,
}

/// A job that was left on a server.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct JobStarted {
    /// The server, when it was rented for the job.
    pub(crate) server: Option<Rented>,
    pub(crate) job: JobShown,
}

impl JobsArgs {
    /// Whether its exit code is the one of a job.
    pub(crate) fn waits(&self) -> bool {
        matches!(self.command, Some(JobsCommand::Wait(_)))
    }
}

pub(crate) fn run(args: &JobsArgs, output: Output) -> Result<u8, Refusal> {
    match &args.command {
        Some(JobsCommand::Start(start)) => return start::run(start, output).map(|()| 0),
        Some(JobsCommand::Output(show)) => return output::run(show, output).map(|()| 0),
        Some(JobsCommand::Wait(one)) => return wait(one, output),
        Some(JobsCommand::Fetch(fetch)) => return saves::fetch(fetch, output).map(|()| 0),
        _ => {}
    }
    let engine = engine()?;
    let jobs = Jobs::of(&engine);
    match &args.command {
        Some(JobsCommand::Show(one)) => {
            let id = jobs.find(&one.job)?.id;
            asked(output, async |asked| {
                jobs.tend(&id, Tending::default(), asked).await
            })?;
            output.answer(&jobs.show(&id)?)?;
        }
        Some(JobsCommand::Stop(one)) => {
            let id = jobs.find(&one.job)?.id;
            asked(output, async |asked| jobs.stop(&id, asked).await)?;
            output.answer(&jobs.show(&id)?)?;
        }
        Some(JobsCommand::Saves(one)) => {
            let id = jobs.find(&one.job)?.id;
            asked(output, async |asked| {
                jobs.tend(&id, Tending::default(), asked).await
            })?;
            output.answer(&saves::SaveList::of(&jobs, &id)?)?;
        }
        Some(JobsCommand::DeleteSaves(one)) => {
            let job = jobs.find(&one.job)?;
            if !job.state.is_over() {
                return Err(Refusal::new(
                    Cause::Busy,
                    format!("Job {} is not over, and may go on from its saves", job.id),
                    format!("Stop it first: anyrig jobs stop {}", job.id),
                ));
            }
            anyrig_actions::run(jobs.delete_saves(&job))?;
            output.answer(&jobs.show(&job.id)?)?;
        }
        _ => {
            if !args.known {
                asked(output, async |asked| {
                    jobs.tend_all(Tending::default(), asked).await
                })?;
            }
            output.answer(&jobs.view(!args.all)?)?;
        }
    }
    jobs.watch();
    Ok(0)
}

/// The engine for whatever works on jobs that there are.
fn engine() -> Result<Engine, Refusal> {
    Engine::to_look(PROVIDERS, Home::open()?)
}

/// Runs the work until it is done or somebody presses Ctrl+C, which only ends the looking. The job goes on.
fn asked<T>(
    output: Output,
    work: impl AsyncFnOnce(&Asked) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    anyrig_actions::run(async {
        let asked = Arc::new(Asked::default());
        let told = asked.clone();
        signals::watch(output, move || {
            (told.ask() > 1).then(|| {
                Refusal::new(
                    Cause::Stopped,
                    "It was stopped at once. The job goes on",
                    "Look again: anyrig jobs",
                )
            })
        })?;
        work(&asked).await
    })
}

fn wait(one: &One, output: Output) -> Result<u8, Refusal> {
    let engine = engine()?;
    let jobs = Jobs::of(&engine);
    let id = jobs.find(&one.job)?.id;
    let job = asked(output, async |asked| {
        let mut said = None;
        jobs.wait(&id, asked, |job| {
            let now = (job.state, job.problem.clone());
            if !output.json && said.as_ref() != Some(&now) {
                output.note(&match &job.problem {
                    Some(why) => format!("{}. Trying again", why.message.trim_end_matches('.')),
                    None => format!("the job is {}", job.state.word()),
                });
                said = Some(now);
            }
            Ok(())
        })
        .await
    })?;
    if !job.state.is_over() {
        return Err(Refusal::new(
            Cause::Stopped,
            "It stopped waiting. The job goes on",
            format!("Wait again: anyrig jobs wait {id}"),
        ));
    }
    let shown = jobs.show(&id)?;
    let Some(code) = job.exit_code else {
        return Err(Refusal::new(
            match job.state {
                JobState::Stopped => Cause::Stopped,
                _ => Cause::JobLost,
            },
            format!("The job has no exit code. It is {}", shown.line.state_words),
            format!("See what is known: anyrig jobs show {id}"),
        ));
    };
    output.answer(&shown)?;
    Ok(u8::try_from(code).unwrap_or(u8::MAX))
}

impl Answer for JobStarted {
    fn text(&self) -> String {
        let id = &self.job.line.id;
        // The person closes this computer after this, so what gets lost by that is said now.
        let until = match (&self.job.job.results, self.job.server_ends_at) {
            (Some(_), _) | (None, None) => String::new(),
            (None, Some(end)) => format!(
                "Its output is on the server until {}. This computer has to be on once before that, or all of it is lost \
                 with the server.\n",
                times().whole(end)
            ),
        };
        let server = match &self.server {
            Some(rented) => format!("\n{}\n", rented.says()),
            None => String::new(),
        };
        format!(
            "{server}\nThe job runs, and you can close this computer. Its ID is {id}.\n{until}See what it prints: anyrig \
             jobs output {id} --follow\nWait for it: anyrig jobs wait {id}\nStop it: anyrig jobs stop {id}\n"
        )
    }
}

impl Answer for JobList {
    fn text(&self) -> String {
        let mut text = if self.jobs.is_empty() {
            "No background job is open. See the ones that are over: anyrig jobs --all\n".to_owned()
        } else {
            let columns = [
                ("Job", false),
                ("Server", false),
                ("State", false),
                ("Took", true),
                ("Last line", false),
                ("ID", false),
            ];
            let rows: Vec<_> = self.jobs.iter().map(row).collect();
            table(columns, &rows)
        };
        for refusal in self
            .jobs
            .iter()
            .filter_map(|job| job.problem.as_ref())
            .chain(&self.damaged)
        {
            text += &format!(
                "\nProblem: {}\nTo fix it: {}\n",
                clean(&refusal.message),
                clean(&refusal.fix)
            );
        }
        text
    }
}

fn times() -> Times {
    Times {
        zone: TimeZone::system(),
        twelve_hours: false,
    }
}

/// The widest that a cell of a list gets.
const CELL: usize = 48;

fn row(job: &JobLine) -> [String; 6] {
    let cut = |text: &str| -> String {
        if text.chars().count() > CELL {
            text.chars().take(CELL - 3).chain("...".chars()).collect()
        } else {
            text.to_owned()
        }
    };
    let state = if job.is_old {
        format!("{}, not seen lately", job.state_words)
    } else {
        job.state_words.clone()
    };
    [
        cut(&job.name),
        job.server_name.clone().unwrap_or_else(|| "none".to_owned()),
        cut(&state),
        job.seconds.map_or_else(
            || "not known".to_owned(),
            |it| span(SignedDuration::from_secs(it)),
        ),
        cut(&job.last_line),
        job.id.clone(),
    ]
}

impl Answer for JobShown {
    fn text(&self) -> String {
        let (line, job) = (&self.line, &self.job);
        let mut lines = vec![
            ("Job", line.id.clone()),
            ("Command", job.command.join(" ")),
            ("State", line.state_words.clone()),
            (
                "Server",
                match (&line.server_name, &line.server) {
                    (Some(name), Some(id)) => format!("{name}, {id}"),
                    (None, Some(id)) => id.clone(),
                    _ => "none".to_owned(),
                },
            ),
        ];
        for lost in &self.lost {
            let name = lost.name.as_deref().unwrap_or("not known");
            lines.push(("Server before", format!("{name}, {}", lost.id)));
        }
        let times = times();
        let at = |at| times.whole(at);
        lines.push((
            "Cost so far",
            self.cost_so_far.map_or_else(
                || "not known".to_owned(),
                |it| format!("{}, at the price of each start", cost(it)),
            ),
        ));
        lines.extend(self.server_ends_at.map(|end| ("Server ends", at(end))));
        lines.extend(line.started_at.map(|it| ("Started", at(it))));
        lines.extend(line.ended_at.map(|it| ("Ended", at(it))));
        lines.extend(line.seen_at.map(|it| ("Last seen", at(it))));
        let brought =
            |what: anyrig_jobs::Stream| format!("{} of {}", bytes(what.here), bytes(what.there));
        lines.push(("Output here", brought(job.out)));
        lines.push(("Errors here", brought(job.err)));
        if let Some(how) = &job.checked_by {
            lines.push(("Checked by", how.clone()));
        }
        if let Some(why) = &job.no_room {
            lines.push(("Not all of it", why.clone()));
        }
        for wanted in &job.pulls {
            let came = match (wanted.came, &wanted.why) {
                (anyrig_jobs::Came::Whole, _) => format!("{} is at {}", wanted.from, wanted.to),
                (_, Some(why)) => format!("{}: {why}", wanted.from),
                _ => format!("{} is not here yet", wanted.from),
            };
            lines.push(("File", came));
        }
        for save in &self.saves {
            let what = if save.is_whole() {
                format!("{}, {}", bytes(save.bytes), at(save.made_at))
            } else {
                format!("not whole: {}", save.state)
            };
            lines.push(("Save", format!("{} in {}: {what}", save.number, save.place)));
        }
        lines.extend(
            job.saves_until
                .map(|until| ("Saving works until", at(until))),
        );
        if let Some(off) = job.clock_off {
            lines.push((
                "Its clock",
                format!("is off by {off} seconds, and its times are by that clock"),
            ));
        }
        if let Some(why) = &job.problem {
            lines.push(("Problem", why.message.clone()));
            lines.push(("To fix it", why.fix.clone()));
        }
        facts(&lines)
    }
}
