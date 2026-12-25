//! The provider's own command line, for what anyrig does not cover: with the chosen account and region, and
//! never by mistake for a server that nothing would end.

use std::{env, ffi::OsString, process::Command};

use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_provider_contract::{Does, Tool};
use anyrig_types::cause::{Cause, Refusal};

use crate::{Providers, project, start};

/// What somebody wants to run.
#[derive(Clone, Copy, Debug)]
pub struct Raw<'a> {
    /// Without one it is the default account.
    pub account: Option<&'a String>,
    pub region: Option<&'a String>,
    /// The words for the provider's program.
    pub words: &'a [OsString],
    /// The person knows that nothing would end what this starts.
    pub is_forced: bool,
}

/// It may run now.
#[derive(Debug)]
pub struct Ready {
    pub command: Command,
    /// What the person has to know first.
    pub warning: Option<String>,
    tool: Tool,
}

/// The command, unless it starts a server or nobody here can tell whether it does. It needs no records, so it
/// also works when they cannot be read.
pub fn raw(
    providers: Providers,
    home: &Home,
    config: &Config,
    raw: Raw<'_>,
) -> Result<Ready, Refusal> {
    let (name, account) = start::account(config, raw.account).map_err(|wrong| wrong.refusal)?;
    let region = match raw.region {
        Some(region) => Some(region.clone()),
        None => project::region(config, None, account).map_err(|wrong| wrong.refusal)?,
    };
    let title = (providers.title)(&account.provider);
    let provider = (providers.open)(&account.provider, &account.profile, home)?;
    let tool = provider.tool(region.as_deref()).ok_or_else(|| {
        Refusal::new(
            Cause::Unsupported,
            format!("{title} has no command line of its own that anyrig knows"),
            "Use the provider's own page",
        )
    })?;
    let program = tool.program;
    let warning = match (provider.does(raw.words), raw.is_forced) {
        (Does::ChoosesAnother, _) => {
            return Err(Refusal::new(
                Cause::Usage,
                format!("The words for {program} choose a login or a region, and anyrig does that"),
                format!(
                    "Leave them out there, and choose before the two dashes: anyrig cli --account {name} \
                     --region <region> -- <words>"
                ),
            ));
        }
        (Does::StartsNothing, _) => None,
        (Does::Starts, true) => Some(format!(
            "this starts a server past anyrig. Nothing will end it: it has no time limit, no cap counts \
             it, and no record names it. End it yourself, and look for it with: anyrig ps --all --account \
             {name}"
        )),
        (Does::CannotTell, true) => Some(format!(
            "anyrig cannot tell whether this starts a server. If it does, nothing will end that server. \
             Look for it with: anyrig ps --all --account {name}"
        )),
        (Does::Starts, false) => {
            return Err(Refusal::new(
                Cause::Usage,
                "This starts a server that nothing would end, so it was not run",
                "Start one that ends by itself: anyrig up. To run this all the same, add --force before \
                 the two dashes",
            ));
        }
        (Does::CannotTell, false) => {
            return Err(Refusal::new(
                Cause::Usage,
                "anyrig cannot tell whether this starts a server that nothing would end, so it was not \
                 run",
                "To start a server, use: anyrig up. If this starts none, or you will end it yourself, add \
                 --force before the two dashes",
            ));
        }
    };
    Ok(Ready {
        command: command(&tool, raw.words, env::vars_os().map(|(name, _)| name)),
        warning,
        tool,
    })
}

fn command(tool: &Tool, words: &[OsString], variables: impl Iterator<Item = OsString>) -> Command {
    let mut command = Command::new(tool.program);
    command.args(&tool.before).args(words);
    let beginning = tool.variables.as_bytes();
    for name in variables.filter(|name| name.as_encoded_bytes().starts_with(beginning)) {
        if tool.kept.iter().all(|kept| name != *kept) {
            command.env_remove(name);
        }
    }
    command.envs(tool.set.iter().copied());
    command
}

impl Ready {
    /// Why the program did not even begin.
    pub fn not_begun(&self, why: &std::io::Error) -> Refusal {
        let Tool {
            program, install, ..
        } = self.tool;
        if why.kind() == std::io::ErrorKind::NotFound {
            return Refusal::new(
                Cause::NoLogin,
                format!("The program {program} is not on this computer, or not on your PATH"),
                format!("Install it: {install}"),
            );
        }
        Refusal::new(
            Cause::NoLogin,
            format!("The program {program} did not begin: {why}"),
            format!("See whether it runs by itself: {program} --version"),
        )
    }
}
