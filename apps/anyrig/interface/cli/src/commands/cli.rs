//! `anyrig cli`: the provider's own command line, in this program's place.

use std::{convert::Infallible, ffi::OsString, os::unix::process::CommandExt};

use anyrig_actions::{
    given,
    tool::{self, Raw},
};
use anyrig_base::home::Home;
use anyrig_types::cause::{Cause, Refusal};

use crate::{
    commands::{PROVIDERS, config},
    output::Output,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Cli {
    /// The account, by its name in config.toml. The default one when left out
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    account: Option<String>,
    /// The region. The project's or the account's own when left out
    #[arg(long, value_name = "REGION", value_parser = given::word)]
    region: Option<String>,
    /// Run it also when it starts a server, or when anyrig cannot tell. Nothing will end that server
    #[arg(long)]
    force: bool,
    /// The words for the provider's program, behind two dashes
    #[arg(last = true, required = true, value_name = "WORDS")]
    words: Vec<OsString>,
}

/// It only comes back when the provider's program did not begin.
pub(crate) fn run(cli: &Cli, output: Output) -> Result<Infallible, Refusal> {
    let home = Home::open()?;
    let config = config(&home)?;
    let raw = Raw {
        account: cli.account.as_ref(),
        region: cli.region.as_ref(),
        words: &cli.words,
        is_forced: cli.force,
    };
    let mut ready = tool::raw(PROVIDERS, &home, &config, raw)?;
    if output.json {
        return Err(Refusal::new(
            Cause::Usage,
            "The provider's program answers in its own words, and --json is only for anyrig's",
            "Leave --json out, and ask that program for JSON behind the two dashes if it can write it",
        ));
    }
    if let Some(warning) = &ready.warning {
        output.note(warning);
    }
    let why = ready.command.exec();
    Err(ready.not_begun(&why))
}
