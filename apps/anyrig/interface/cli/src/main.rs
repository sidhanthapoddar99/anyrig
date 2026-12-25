//! The `anyrig` program.

mod args;
mod ask;
mod commands;
mod copying;
mod filter;
mod fleets_help;
mod help;
mod lasting;
mod look;
mod output;
mod renting;
#[cfg(test)]
mod schemas;
mod signals;
mod since;
mod table;

use std::{
    env,
    io::{self, IsTerminal},
    process::ExitCode,
};

use anyrig_types::cause::{Cause, Refusal};
use clap::{FromArgMatches, error::ErrorKind};

use crate::{
    args::{Args, Command, ConfigCommand},
    output::Output,
};

/// The version of the program people install. A release raises only this file.
const VERSION: &str = include_str!("../../../VERSION").trim_ascii();

fn main() -> ExitCode {
    let words: Vec<_> = env::args_os().collect();
    // Known before the words are understood, because a misspelled command is answered in JSON too.
    let output = Output::for_words(&words);
    let read = help::command().try_get_matches_from(&words);
    match read.and_then(|read| Args::from_arg_matches(&read)) {
        Ok(args) => match run(args, output) {
            Ok(code) => ExitCode::from(code),
            Err(refusal) => output.refuse(refusal),
        },
        Err(error) if matches!(error.kind(), ErrorKind::DisplayHelp) => {
            output.print(&error.render().to_string());
            ExitCode::SUCCESS
        }
        Err(error) if output.json => output.refuse(misspelled(&error)),
        Err(error) => {
            eprint!("{}", error.render());
            ExitCode::from(output.code(Cause::Usage))
        }
    }
}

/// Runs what was asked for, and gives the exit code. Only a command on a server and a provider's own
/// program bring one of their own.
fn run(args: Args, output: Output) -> Result<u8, Refusal> {
    match &args.command {
        Some(Command::Ssh(ssh)) if !args.version => commands::ssh::run(ssh, output),
        Some(Command::Exec(exec)) if !args.version => commands::exec::run(exec, output),
        Some(Command::Run(run)) if !args.version => commands::run::run(run, output),
        Some(Command::Cli(cli)) if !args.version => {
            commands::cli::run(cli, output).map(|never| match never {})
        }
        Some(Command::Jobs(jobs)) if !args.version => {
            let code = commands::jobs::run(jobs, output)?;
            if !jobs.waits() {
                look::after_a_command(output);
            }
            Ok(code)
        }
        Some(Command::Fleets(fleets)) if !args.version => {
            let code = commands::fleets::run(fleets, output)?;
            if !fleets.waits() {
                look::after_a_command(output);
            }
            Ok(code)
        }
        _ => run_here(args, output).map(|()| 0),
    }
}

fn run_here(args: Args, output: Output) -> Result<(), Refusal> {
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
        None => commands::tui::run("overview", output),
        Some(Command::Tui { page }) => commands::tui::run(&page, output),
        Some(Command::Up(up)) => told(commands::up::run(&up, output), output),
        Some(Command::Ps(ps)) => told(commands::ps::run(&ps, output), output),
        Some(Command::Extend(extend)) => told(commands::extend::run(&extend, output), output),
        Some(Command::Down(down)) => told(commands::down::run(&down, output), output),
        Some(Command::Models(models)) => told(commands::models::run(&models, output), output),
        Some(Command::Pools(pools)) => told(commands::pools::run(&pools, output), output),
        Some(Command::Push(push)) => told(commands::push::run(&push, output), output),
        Some(Command::Pull(pull)) => told(commands::pull::run(&pull, output), output),
        Some(Command::Stop(stop)) => told(commands::stop::run(&stop, output), output),
        Some(Command::Forward(forward)) => commands::forward::run(&forward, output),
        Some(Command::Server(server)) => told(commands::server::run(&server, output), output),
        Some(Command::Clean(clean)) => told(commands::clean::run(&clean, output), output),
        Some(Command::History(history)) => told(commands::history::run(&history, output), output),
        Some(Command::Samples(samples)) => told(commands::samples::run(&samples, output), output),
        Some(Command::Cost(cost)) => told(commands::cost::run(&cost, output), output),
        Some(Command::Usage(usage)) => told(commands::usage::run(&usage, output), output),
        Some(Command::Status(status)) => told(commands::status::run(&status, output), output),
        Some(Command::Login(login)) => told(commands::login::run(&login, output), output),
        Some(Command::Unblock(unblock)) => told(commands::unblock::run(&unblock, output), output),
        Some(Command::Types(types)) => told(commands::types::run(&types, output), output),
        Some(Command::Choose(asked)) => told(commands::choose::run(&asked, output), output),
        Some(Command::Regions(regions)) => told(commands::regions::run(&regions, output), output),
        Some(Command::Prices(prices)) => told(commands::prices::run(&prices, output), output),
        Some(Command::Quotas(of)) => told(commands::quotas::run(&of, output), output),
        Some(Command::Reserved(of)) => told(commands::reserved::run(&of, output), output),
        Some(Command::Bucket(bucket)) => told(commands::bucket::run(&bucket, output), output),
        Some(Command::Snapshot(its)) => told(commands::snapshot::run(&its, output), output),
        Some(Command::Image(image)) => told(commands::image::run(&image, output), output),
        Some(Command::Registry(its)) => told(commands::registry::run(&its, output), output),
        Some(Command::Credits(credits)) => told(commands::credits::run(&credits, output), output),
        Some(Command::Report(report)) => told(commands::report::run(&report, output), output),
        Some(Command::Config {
            command: ConfigCommand::Show,
        }) => told(commands::config::show(output), output),
        Some(Command::Web { port }) => told(commands::web::run(port, output), output),
        Some(Command::Service { command }) => commands::service::run(command, output),
        Some(Command::Serve { port, page }) => commands::serve::run(port, page.as_deref(), output),
        Some(Command::Update { pin, unpin }) => {
            commands::update::run(pin.as_deref(), unpin, output)
        }
        Some(Command::Uninstall { purge }) => commands::uninstall::run(purge, output),
        Some(Command::Look) => look::now(),
        Some(
            Command::Ssh(_)
            | Command::Exec(_)
            | Command::Run(_)
            | Command::Cli(_)
            | Command::Jobs(_)
            | Command::Fleets(_),
        ) => Err(Refusal::internal(
            "This command has an exit code of its own",
        )),
    }
}

/// After a command that went well, a person also hears of a newer release.
fn told(result: Result<(), Refusal>, output: Output) -> Result<(), Refusal> {
    if result.is_ok() {
        look::after_a_command(output);
    }
    result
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
