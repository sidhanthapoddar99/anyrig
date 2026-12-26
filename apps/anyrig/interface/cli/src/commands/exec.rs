//! `anyrig exec`: one command on a server. What it prints goes through as it comes, and its code is this
//! program's own.

use std::{
    ffi::OsString,
    fs::File,
    io::{self, IsTerminal, Read, Write},
    os::fd::AsFd,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use anyrig_access::{Ends, Ran, Wanted};
use anyrig_actions::{Engine, container, find, given};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_jobs::Jobs;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    own::Checked,
    record::Body,
    used::RunUse,
    words::{clean, count},
};
use anyrig_usage::{
    advice::advise,
    alongside::{after, alongside},
    fit::Verdict,
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::{
        PROVIDERS,
        jobs::{JobStarted, leave::Leave},
    },
    output::{Answer, Output},
    signals,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Exec {
    /// The server, by its name or its ID
    #[arg(value_name = "SERVER", value_parser = given::word)]
    server: String,
    /// The folder on the server to run it in. The default is the folder of the last push. A path without / or
    /// ~ in front begins there too
    #[arg(long, value_name = "DIR")]
    cwd: Option<OsString>,
    /// Keep what the server does meanwhile, once a second: CPU, memory, disks, network and GPUs. See it with
    /// anyrig samples
    #[arg(long)]
    sample: bool,
    /// End the command on the server after this time, such as 30m, with everything it started. The server does it
    /// by its own clock, also when this computer is off by then
    #[arg(long, value_name = "TIME", value_parser = given::time)]
    limit: Option<SignedDuration>,
    /// Run it in this container image, such as ubuntu:24.04. The server needs docker. For an image in the registry
    /// of the server's own account anyrig gets a login that ends by itself, and leaves none on the server
    #[arg(long = "in", value_name = "IMAGE", value_parser = given::word)]
    image: Option<String>,
    /// Leave it running there as a job, and come back at once. It goes on when this computer is off. See it again:
    /// anyrig jobs
    #[arg(long, conflicts_with_all = ["sample", "limit", "image"])]
    background: bool,
    #[command(flatten)]
    leave: Leave,
    /// The program and its arguments, behind two dashes. They arrive exactly as given, and no shell reads
    /// them. For a pipe or a variable of the server, run one: -- sh -c 'ls | wc -l'. What is kept of it here has
    /// [secret] in the place of each password that anyrig knows by its name or its look. A word alone gives
    /// nothing away, so pipe such a password in
    #[arg(last = true, required = true, value_name = "COMMAND")]
    command: Vec<OsString>,
}

/// A command that ended by itself, whatever its code.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Executed {
    /// anyrig's own ID of this run.
    pub(crate) id: RecordId,
    pub(crate) server: RecordId,
    pub(crate) server_name: String,
    /// The program and its arguments. What is no text is written with a sign in its place, and a secret as `[secret]`.
    pub(crate) command: Vec<String>,
    /// The folder on the server that it ran in. Nothing for the user's home there.
    pub(crate) folder: Option<String>,
    /// The command's own code. One that a signal ended has 128 and the signal's number.
    pub(crate) exit_code: u8,
    #[schemars(with = "String")]
    pub(crate) started_at: Timestamp,
    #[schemars(with = "String")]
    pub(crate) ended_at: Timestamp,
    /// The files on this computer with what it printed.
    pub(crate) stdout: PathBuf,
    pub(crate) stderr: PathBuf,
    /// Whether the two files hold all of it. They do not when this computer's disk was full.
    pub(crate) is_whole: bool,
    /// How many samples of the server are kept. Nothing when none were asked for.
    pub(crate) samples: Option<usize>,
    /// When the server ends by itself. Nothing for one of the person's own servers, which has no end.
    #[schemars(with = "Option<String>")]
    pub(crate) server_ends_at: Option<Timestamp>,
}

/// Gives the code that the command ended with.
pub(crate) fn run(exec: &Exec, output: Output) -> Result<u8, Refusal> {
    if exec.background {
        return leave(exec, output).map(|()| 0);
    }
    if exec.leave.is_given() {
        return Err(Refusal::new(
            Cause::Usage,
            "These options are for a job that goes on by itself",
            "Add --background, or leave them out",
        ));
    }
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let record = find::to_work_on(&engine, &exec.server)?.on_record(&engine)?;
    let host = engine.host(&record);
    let end = host.end()?;
    engine.find_again(&record);
    // Whoever reads the errors of the command in a file gets nothing but those.
    let has_a_reader = !output.json && io::stderr().is_terminal();
    if let Some(end) = end.filter(|_| has_a_reader) {
        output.note(&engine.runs_until(&clean(&record.name), end));
    }
    let ends = ends(output);
    let (ran, used) = anyrig_actions::run(async {
        let asked = Arc::new(Asked::default());
        let told = asked.clone();
        signals::watch(output, move || {
            if told.ask() == 1 && has_a_reader {
                output.note(
                    "ending the command on the server, with everything it started. Press Ctrl+C again to stop \
                     at once",
                );
            }
            None
        })?;
        let wanted = Wanted {
            command: &exec.command,
            folder: exec.cwd.as_deref(),
            samples: exec.sample,
            // Longer than any limit that is taken, so it is refused and not cut.
            limit: exec
                .limit
                .map(|limit| Duration::try_from(limit).unwrap_or(Duration::MAX)),
            container: None,
        };
        let container = match &exec.image {
            Some(image) => {
                if has_a_reader {
                    output.note(&format!("fetching image {}", clean(image)));
                }
                Some(tokio::select! {
                    fetched = container::fetch(&engine, &record, &host, image) => fetched?,
                    () = asked.reaches(1) => return Err(Refusal::new(
                        Cause::Stopped,
                        "It was told to stop while the image was fetched, and nothing ran",
                        "Ask again when you need it",
                    )),
                })
            }
            None => None,
        };
        let work = async {
            match &container {
                Some(container) => host.run_in(container, &wanted, ends, &asked).await,
                None => host.run(&wanted, ends, &asked).await,
            }
        };
        let ran = match alongside(&engine, &record.id, work).await {
            Err(why) => return Err(engine.or_taken_back(&record, why).await),
            Ok(ran) => ran,
        };
        let took = ran.ended_at.duration_since(ran.record.created_at);
        let used = after(&engine, &record.id, &ran.record.id, took).await;
        Ok::<_, Refusal>((ran, used))
    })?;
    let code = ran.exit_code;
    if let Some(news) = host.news().filter(|_| has_a_reader) {
        output.note(&news);
    }
    if output.json {
        output.answer(&Executed::of(ran, &record.name, end)?)?;
    } else if has_a_reader {
        about(&engine.home, &ran)
            .iter()
            .for_each(|text| output.note(text));
        let checked = record.own_server().and_then(|own| own.checked.as_ref());
        if code == 127 && checked.is_some_and(Checked::is_a_mac) {
            output.note(
                "a Mac gives a command over ssh a short PATH. For the programs of Homebrew: -- zsh -lc '<command>'",
            );
        }
        // One line, and only for a person, once nothing of the command comes any more.
        if let Some(used) = used {
            tell(&engine, &used, output);
        }
    }
    Ok(code)
}

/// What to know about what is kept of a run.
pub(crate) fn about(home: &Home, ran: &Ran) -> Vec<String> {
    let id = &ran.record.id;
    let mut all = Vec::new();
    // This computer's disk was full.
    if !ran.is_whole {
        let folder = home.run(id);
        all.push(format!(
            "not all that it printed is kept in {}",
            folder.display()
        ));
    }
    let Some(samples) = &ran.samples else {
        return all;
    };
    all.extend(samples.problem.clone());
    if samples.count > 0 {
        let count = count(samples.count, "sample");
        all.push(format!(
            "{count} of the server are kept. See them: anyrig samples {id}"
        ));
    }
    all
}

impl Executed {
    pub(crate) fn of(ran: Ran, server_name: &str, end: Option<Timestamp>) -> Result<Self, Refusal> {
        let Body::Run(run) = ran.record.body else {
            return Err(Refusal::internal("The record of a run is no run"));
        };
        Ok(Self {
            id: ran.record.id,
            server: run.server,
            server_name: server_name.to_owned(),
            command: run.command,
            folder: run.folder,
            exit_code: ran.exit_code,
            started_at: ran.record.created_at,
            ended_at: ran.ended_at,
            stdout: ran.stdout,
            stderr: ran.stderr,
            is_whole: ran.is_whole,
            samples: ran.samples.map(|samples| samples.count),
            server_ends_at: end,
        })
    }
}

/// This program's own three streams, for the command. A program that asked for JSON finds what the command
/// printed in its two files.
pub(crate) fn ends(output: Output) -> Ends {
    let input = input();
    if output.json {
        return Ends {
            input,
            ..Ends::default()
        };
    }
    Ends {
        input,
        out: copy_of(io::stdout()),
        err: copy_of(io::stderr()),
    }
}

/// What the command used, when somebody can tell which machine would have done.
fn tell(engine: &Engine, used: &RunUse, output: Output) {
    let Ok(others) = engine.store.run_uses() else {
        return;
    };
    let advice = advise(used, &others, None);
    if [Verdict::Smaller, Verdict::Bigger].contains(&advice.verdict) {
        output.note(&format!(
            "{} More: anyrig usage {} --look",
            advice.text, used.run
        ));
    }
}

/// Leaves the command on the server. What is piped into this program does not reach it, because nobody would be
/// there to send it.
fn leave(exec: &Exec, output: Output) -> Result<(), Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let record = find::to_work_on(&engine, &exec.server)?.on_record(&engine)?;
    engine.find_again(&record);
    let jobs = Jobs::of(&engine);
    let begin = exec.leave.begin(&jobs, &exec.command, exec.cwd.as_ref())?;
    let ends = record.server().map(|server| server.reserved_end);
    let job = anyrig_actions::run(async {
        jobs.check_buckets(&begin, ends).await?;
        jobs.begin(&record, &begin).await
    });
    // Also when nobody can tell whether it began.
    jobs.watch();
    let job = job?;
    output.answer(&JobStarted {
        server: None,
        job: jobs.show(&job.id)?,
    })
}

/// What is piped into this program is for the command. A person's own typing is not, because Ctrl+C belongs
/// to anyrig here.
fn input() -> Option<Box<dyn Read + Send>> {
    let input = io::stdin();
    if input.is_terminal() {
        return None;
    }
    let input = input.as_fd().try_clone_to_owned().ok()?;
    Some(Box::new(File::from(input)))
}

/// The stream itself, because Rust's own one waits for the end of each line.
fn copy_of(stream: impl AsFd) -> Option<Box<dyn Write + Send>> {
    let stream = stream.as_fd().try_clone_to_owned().ok()?;
    Some(Box::new(File::from(stream)))
}

impl Answer for Executed {
    /// A person gets what the command itself printed.
    fn text(&self) -> String {
        String::new()
    }
}
