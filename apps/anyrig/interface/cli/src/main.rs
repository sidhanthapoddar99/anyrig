//! The `anyrig` program.

mod args;
mod commands;
mod look;
mod output;
#[cfg(test)]
mod schemas;

use std::{
    env,
    io::{self, IsTerminal},
    process::ExitCode,
};

use anyrig_types::cause::{Cause, Refusal};
use clap::{Parser, error::ErrorKind};

use crate::{
    args::{Args, Command, ConfigCommand},
    output::Output,
};

/// The version of the program people install. A release raises only this file.
const VERSION: &str = include_str!("../../../VERSION").trim_ascii();

fn main() -> ExitCode {
    let words: Vec<_> = env::args_os().collect();
    // Known before the words are understood, because a misspelled command is answered in JSON too.
    let output = Output {
        json: words.iter().skip(1).any(|word| word == "--json"),
    };
    match Args::try_parse_from(&words) {
        Ok(args) => match run(args, output) {
            Ok(()) => ExitCode::SUCCESS,
            Err(refusal) => output.refuse(refusal),
        },
        Err(error) if matches!(error.kind(), ErrorKind::DisplayHelp) => {
            output.print(&error.render().to_string());
            ExitCode::SUCCESS
        }
        Err(error) if output.json => output.refuse(misspelled(&error)),
        Err(error) => {
            eprint!("{}", error.render());
            ExitCode::from(Cause::Usage.exit_code())
        }
    }
}

fn run(args: Args, output: Output) -> Result<(), Refusal> {
    if args.version {
        return commands::version::run(output);
    }
    match args.command {
        None if output.json || !io::stdin().is_terminal() || !io::stdout().is_terminal() => {
            Err(Refusal::new(
                Cause::Usage,
                "No command was given, and the terminal UI needs a terminal",
                "See every command: anyrig --help",
            ))
        }
        None => commands::tui::run("overview"),
        Some(Command::Tui { page }) => commands::tui::run(&page),
        Some(Command::Status) => {
            commands::status::run(output)?;
            look::after_a_command(output);
            Ok(())
        }
        Some(Command::Config {
            command: ConfigCommand::Show,
        }) => {
            commands::config::show(output)?;
            look::after_a_command(output);
            Ok(())
        }
        Some(Command::Serve { port, page }) => commands::serve::run(port, page.as_deref(), output),
        Some(Command::Update { pin, unpin }) => {
            commands::update::run(pin.as_deref(), unpin, output)
        }
        Some(Command::Uninstall { purge }) => commands::uninstall::run(purge, output),
        Some(Command::Look) => look::now(),
    }
}

/// The first sentence of clap's own report. The rest repeats the help.
fn misspelled(error: &clap::Error) -> Refusal {
    let report = error.render().to_string();
    let first = report.lines().next().unwrap_or_default();
    Refusal::new(
        Cause::Usage,
        first.trim_start_matches("error: "),
        "See how it is written: anyrig --help",
    )
}
