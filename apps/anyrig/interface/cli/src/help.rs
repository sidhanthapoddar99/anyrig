//! The help: every command under what a person wants to do, each with one example that works as it stands.

use std::fmt::Write;

use clap::{Command, CommandFactory};

use crate::args::Args;

/// A command's example, by its name.
type Example = (&'static str, &'static str);

/// What a person wants to do, and the commands for it.
const GROUPS: [(&str, &[Example]); 4] = [
    (
        "Start a server, and end it",
        &[
            ("up", "anyrig up --type t3.small --for 2h --name demo"),
            ("extend", "anyrig extend demo --for 1h"),
            ("down", "anyrig down demo"),
        ],
    ),
    (
        "Work on a server",
        &[
            ("ssh", "anyrig ssh demo"),
            ("exec", "anyrig exec demo -- uname -a"),
        ],
    ),
    (
        "See what runs, what ran and what it costs",
        &[
            ("ps", "anyrig ps"),
            ("history", "anyrig history --since 7d"),
            ("status", "anyrig status"),
            ("tui", "anyrig tui spending"),
            ("serve", "anyrig serve"),
        ],
    ),
    (
        "Set anyrig up, and keep it new",
        &[
            ("config", "anyrig config show"),
            ("update", "anyrig update"),
            ("uninstall", "anyrig uninstall"),
        ],
    ),
];

/// What a person needs before the first start.
const FIRST: &str = "\
Before the first start, config.toml needs an account and a cap. It stands in the home, and anyrig status
shows where that is. The profile is the name of a login in the provider's own tool. anyrig never keeps
the login itself.

  [defaults]
  account = \"work\"

  [accounts.work]
  provider = \"aws\"
  profile = \"default\"
  region = \"us-east-1\"

  [caps]
  day = 10";

/// What a script needs to know about the exit code of `exec`.
const CODES: &str = "\
What is piped into anyrig goes to the command.

Exit codes:
  The command's own one, whatever it is. A command that a signal ended has 128 and the signal's number.
  When anyrig fails it is one of its own, from 10 to 99, as anyrig --help lists them. 42 says that the
  connection broke while the command ran, so nobody knows how it ends. In place of 1 and 2, which most
  programs use themselves, it is 125.
  A command can end with one of these too. With --json the answer says which it was: ok is true when the
  command ran to its end, whatever its code.";

const TEMPLATE: &str = "\
{about}

{usage-heading} {usage}

";

/// The words the program understands, with this help.
pub(crate) fn command() -> Command {
    let mut command = Args::command();
    let mut list = String::new();
    let width = GROUPS.iter().flat_map(|(_, commands)| *commands);
    let width = width.map(|(name, _)| name.len()).max().unwrap_or_default();
    for (title, examples) in GROUPS {
        let _ = writeln!(list, "{title}:");
        for (name, example) in examples {
            let about = command
                .find_subcommand(name)
                .and_then(Command::get_about)
                .map(ToString::to_string)
                .unwrap_or_default();
            let _ = writeln!(
                list,
                "  {name:width$}  {about}\n  {:width$}    {example}",
                ""
            );
            let more = match *name {
                "up" => format!("\n\n{FIRST}"),
                "exec" => format!("\n\n{CODES}"),
                _ => String::new(),
            };
            command = command.mut_subcommand(name, |its| {
                its.after_help(format!("Example:\n  {example}{more}"))
            });
        }
        list.push('\n');
    }
    command.help_template(format!(
        "{TEMPLATE}{list}Options:\n{{options}}\n\nThe options of one command: anyrig <command> --help{{after-help}}"
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use clap::FromArgMatches;

    use super::*;

    #[test]
    fn every_command_stands_once_in_the_help_with_an_example_that_can_be_read() {
        let command = command();
        command.clone().debug_assert();
        let mut seen = HashSet::new();
        for (name, example) in GROUPS.iter().flat_map(|(_, commands)| *commands) {
            assert!(seen.insert(*name), "{name} stands there twice");
            let words = example.split(' ');
            let read = command.clone().try_get_matches_from(words).expect(example);
            assert_eq!(read.subcommand_name(), Some(*name), "{example}");
            Args::from_arg_matches(&read).expect(example);
        }
        for one in command.get_subcommands().filter(|one| !one.is_hide_set()) {
            assert!(
                seen.contains(one.get_name()),
                "{} is missing",
                one.get_name()
            );
        }
        let help = command.clone().render_help().to_string();
        for (title, commands) in GROUPS {
            assert!(help.contains(title), "{help}");
            for (_, example) in commands {
                assert!(help.contains(example), "{help}");
            }
        }
    }
}
