//! `anyrig exec`: one command on a server. What it prints goes through as it comes, and its code is this
//! program's own.

use std::{
    ffi::OsString,
    fs::File,
    io::{self, IsTerminal, Read, Write},
    os::fd::AsFd,
    path::PathBuf,
    sync::Arc,
};

use anyrig_access::{Ends, Wanted};
use anyrig_actions::{Engine, container, find, given};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Body,
    words::clean,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::PROVIDERS,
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
    /// Run it in this container image, such as ubuntu:24.04. The server needs docker. For an image in the registry
    /// of the server's own account anyrig gets a login that ends by itself, and leaves none on the server
    #[arg(long = "in", value_name = "IMAGE", value_parser = given::word)]
    image: Option<String>,
    /// The program and its arguments, behind two dashes. They arrive exactly as given, and no shell reads
    /// them. For a pipe or a variable of the server, run one: -- sh -c 'ls | wc -l'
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
    /// The program and its arguments. What is no text is written with a sign in its place.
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
    /// When the server ends by itself.
    #[schemars(with = "String")]
    pub(crate) server_ends_at: Timestamp,
}

/// Gives the code that the command ended with.
pub(crate) fn run(exec: &Exec, output: Output) -> Result<u8, Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let record = find::one(&engine, &exec.server)?.on_record(&engine)?;
    let host = engine.host(&record);
    let end = host.end()?;
    // Whoever reads the errors of the command in a file gets nothing but those.
    let has_a_reader = !output.json && io::stderr().is_terminal();
    if has_a_reader {
        output.note(&engine.runs_until(&clean(&record.name), end));
    }
    let ends = if output.json {
        Ends {
            input: input(),
            ..Ends::default()
        }
    } else {
        Ends {
            input: input(),
            out: copy_of(io::stdout()),
            err: copy_of(io::stderr()),
        }
    };
    let ran = anyrig_actions::run(async {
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
            container: None,
        };
        let Some(image) = &exec.image else {
            return host.run(&wanted, ends, &asked).await;
        };
        if has_a_reader {
            output.note(&format!("fetching image {}", clean(image)));
        }
        let container = tokio::select! {
            fetched = container::fetch(&engine, &record, &host, image) => fetched?,
            () = asked.reaches(1) => return Err(Refusal::new(
                Cause::Stopped,
                "It was told to stop while the image was fetched, and nothing ran",
                "Ask again when you need it",
            )),
        };
        host.run_in(&container, &wanted, ends, &asked).await
    })?;
    if output.json {
        let code = ran.exit_code;
        let Body::Run(run) = ran.record.body else {
            return Err(Refusal::internal("The record of a run is no run"));
        };
        output.answer(&Executed {
            id: ran.record.id,
            server: run.server,
            server_name: record.name.clone(),
            command: run.command,
            folder: run.folder,
            exit_code: code,
            started_at: ran.record.created_at,
            ended_at: ran.ended_at,
            stdout: ran.stdout,
            stderr: ran.stderr,
            is_whole: ran.is_whole,
            server_ends_at: end,
        })?;
        return Ok(code);
    }
    if !ran.is_whole && has_a_reader {
        output.note(&format!(
            "not all that it printed is kept in {}",
            engine.home.run(&ran.record.id).display()
        ));
    }
    Ok(ran.exit_code)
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
