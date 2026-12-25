//! `anyrig login`: the provider's own sign-in, in this terminal.

use std::{
    io::{self, IsTerminal},
    process::Command,
};

use anyrig_actions::login;
use anyrig_base::home::Home;
use anyrig_types::cause::{Cause, Refusal};
use clap::Args;

use super::PROVIDERS;
use crate::output::Output;

#[derive(Debug, Args)]
pub(crate) struct Login {
    /// The provider, or the name of an account in config.toml
    #[arg(value_name = "PROVIDER")]
    name: String,
}

pub(crate) fn run(login: &Login, output: Output) -> Result<(), Refusal> {
    let has_terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    // A program could neither read what the sign-in asks nor answer it, and nobody should sign in for a person.
    if output.json || !has_terminal {
        return Err(Refusal::new(
            Cause::Usage,
            "A sign-in needs a person at a terminal",
            format!(
                "Type it yourself in a terminal: anyrig login {}",
                login.name
            ),
        ));
    }
    let home = Home::open()?;
    let config = super::config(&home)?;
    let its = login::Login::named(PROVIDERS, &home, &config, &login.name);
    let its = anyrig_actions::run(its)?;
    let program = its.sign_in.program.display();
    output.note(&format!(
        "this opens the sign-in of {}, with {program}. anyrig does not see what you type, and does not keep the login",
        its.title
    ));
    let mut command = Command::new(&its.sign_in.program);
    // Its streams are the terminal itself, so nothing of the sign-in passes through anyrig.
    let status = command
        .args(&its.sign_in.args)
        .envs(its.sign_in.env.iter().map(|(name, value)| (name, value)))
        .status()
        .map_err(|e| {
            Refusal::new(
                Cause::NoLogin,
                format!("{program} did not start: {e}"),
                "Install it, then try again",
            )
        })?;
    if !status.success() {
        return Err(Refusal::new(
            Cause::NoLogin,
            format!("The sign-in did not come to its end: {status}"),
            format!(
                "Look at what it said above, then try again: anyrig login {}",
                login.name
            ),
        ));
    }
    // That program can end well and still leave a login that the provider does not take.
    anyrig_actions::run(its.works())?;
    output.print(&format!(
        "You are signed in at {}. See what this login may do: anyrig status",
        its.title
    ));
    Ok(())
}
