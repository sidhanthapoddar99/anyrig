//! `anyrig unblock`: a person says that they looked at an account, and that all is well there.

use std::io::{self, IsTerminal};

use anyrig_actions::block::Standstill;
use anyrig_base::home::Home;
use anyrig_types::cause::{Cause, Refusal};
use clap::Args;

use super::PROVIDERS;
use crate::{ask::Consent, output::Output};

#[derive(Debug, Args)]
pub(crate) struct Unblock {
    /// The name of an account in config.toml, or the provider
    #[arg(value_name = "ACCOUNT")]
    name: String,
}

/// It has no way to say yes in advance, because a program that lifts a block and tries again is what makes one last.
pub(crate) fn run(unblock: &Unblock, output: Output) -> Result<(), Refusal> {
    let has_terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    if output.json || !has_terminal {
        return Err(Refusal::new(
            Cause::Usage,
            "Only a person who has looked at the account can say that it is not blocked",
            format!(
                "Look at it in your browser, then type it yourself in a terminal: anyrig unblock {}",
                unblock.name
            ),
        ));
    }
    let home = Home::open()?;
    let config = super::config(&home)?;
    anyrig_actions::run(async {
        let its = Standstill::named(PROVIDERS, &home, &config, &unblock.name).await?;
        output.print(&its.says());
        Consent::Ask.ask(
            "Did you look there, and is all well with the account?",
            "anyrig still starts nothing there",
        )?;
        its.lift().await?;
        output.print(&format!(
            "anyrig starts something at {} again when you ask for it. Nothing was started now.",
            its.title
        ));
        Ok(())
    })
}
