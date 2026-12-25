//! The help: every command under what a person wants to do, each with one example that works as it stands.

use std::fmt::Write;

use clap::{Command, CommandFactory};

use crate::{
    args::Args,
    fleets_help::{FLEETS, MODELS, POOLS},
};

/// A command's example, by its name.
type Example = (&'static str, &'static str);

/// What a person wants to do, and the commands for it.
const GROUPS: [(&str, &[Example]); 9] = [
    (
        "See if you are ready, and what you can start",
        &[
            ("status", "anyrig status"),
            ("login", "anyrig login google-colab"),
            ("unblock", "anyrig unblock google-colab"),
            ("types", "anyrig types --need cpus=8,mem=32G"),
            ("choose", "anyrig choose --need cpus=8,mem=32G --for 4h"),
            ("regions", "anyrig regions"),
            ("prices", "anyrig prices t3.small"),
            ("quotas", "anyrig quotas"),
            ("reserved", "anyrig reserved"),
        ],
    ),
    (
        "Start a server, and end it",
        &[
            ("up", "anyrig up --type t3.small --for 2h --name demo"),
            ("run", "anyrig run --type t3.small --push . -- ls -la"),
            ("extend", "anyrig extend demo --for 1h"),
            ("down", "anyrig down demo"),
        ],
    ),
    (
        "Keep servers without looking after them",
        &[
            (
                "fleets",
                "anyrig fleets start bench --count 10 --type t3.small --max-usd 5 --each -- ./bench.sh",
            ),
            ("pools", "anyrig pools on ci"),
            (
                "models",
                "anyrig models start chat --vllm Qwen/Qwen3-8B --need gpus=1,gpu-mem=24G --for 4h --idle 1h",
            ),
        ],
    ),
    (
        "Work on a server",
        &[
            ("push", "anyrig push demo ."),
            ("exec", "anyrig exec demo -- uname -a"),
            ("pull", "anyrig pull demo out ./out"),
            ("ssh", "anyrig ssh demo"),
            (
                "jobs",
                "anyrig jobs start --type t3.small --for 2h -- ./work.sh",
            ),
            ("forward", "anyrig forward demo 8080"),
            ("stop", "anyrig stop --all-on demo"),
        ],
    ),
    (
        "Work on your own servers",
        &[
            (
                "server",
                "anyrig server add homelab sid@192.168.1.20 --key ~/.ssh/id_ed25519",
            ),
            ("clean", "anyrig clean homelab --dry-run"),
        ],
    ),
    (
        "Keep files and disks after a server is gone",
        &[
            ("bucket", "anyrig bucket copy ./data bucket:runs/data"),
            ("snapshot", "anyrig snapshot make demo --keep-for 14d"),
            ("image", "anyrig image build tools"),
            ("registry", "anyrig registry ls"),
        ],
    ),
    (
        "See what runs, what ran and what it costs",
        &[
            ("ps", "anyrig ps"),
            ("usage", "anyrig usage --idle"),
            ("history", "anyrig history --since 7d"),
            ("samples", "anyrig samples --csv"),
            ("tui", "anyrig tui spending"),
            ("web", "anyrig web"),
            ("service", "anyrig service"),
            ("serve", "anyrig serve"),
        ],
    ),
    (
        "See where the money goes",
        &[
            ("cost", "anyrig cost --by day"),
            ("credits", "anyrig credits"),
            ("report", "anyrig report --by server --top 5"),
        ],
    ),
    (
        "Set anyrig up, and keep it new",
        &[
            ("config", "anyrig config show"),
            ("cli", "anyrig cli -- sts get-caller-identity"),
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
  day = 10

anyrig status then says whether the login works, and what is missing.

A project can say what a start from its folder may do. Its anyrig.toml stands in the project's folder and counts
in every folder below. It only ever allows less than config.toml. A program needs one, so that nothing starts a
server in a project that never asked for any: that is every start with --json, or without a terminal.

  name = \"loom\"
  providers = [\"aws\"]
  region = \"us-east-1\"

  [caps]
  day = 5
  hours = 4

  [labels]
  team = \"red\"";

/// What a person needs to know before files go to a server.
const PUSH: &str = "\
What goes:
  In a git checkout, the files that git tracks or would add. A folder that git ignores goes whole when it
  is named itself. Outside git everything goes. The .git folder never goes.
  No .env file ever goes, in any folder: .env, .env.local, prod.env, .envrc. The usual templates do:
  .env.template, .env.example, .env.sample. The answer names what was left out.
  Another file with a secret, such as a key, does go, unless git ignores it. See first: --dry-run.

What happens on the server:
  The files take their place there only when all of them have arrived. Until then the last copy stays in use,
  and commands that run already go on.
  A file that was pushed before is written over, also when it was changed on the server. One that is gone
  here is removed there. What a command made there stays.
  A folder that holds something else is refused. --overwrite allows it, and removes nothing.
  From then on, anyrig exec and anyrig ssh begin in that folder.";

/// What a person needs to know before files come from a server.
const PULL: &str = "\
The place here has to be new, or an empty folder, and nothing is written over. It appears only when all files
have arrived. A path without / or ~ in front begins in the folder of the last push.
A link on the server that leads out of the folder does not come, and the answer names it. Nor does a .git
folder, because its settings can make git run a program here. A git repository comes as one file:
  anyrig exec demo -- git bundle create repo.bundle --all
A server that sends a file with a way out of the folder is refused, and nothing of the copy stays.";

/// What a script needs to know about `exec`.
const CODES: &str = "\
It runs in the folder of the last push, and in the user's home there only when nothing was ever pushed. After
a push that broke off it refuses, until you push again or name a folder with --cwd.
On your own server it is anyrig's work folder there instead of the home. Such a server has no end, so a command
whose connection breaks may go on for ever: --limit ends it, and so does anyrig stop.
What is piped into anyrig goes to the command. In a loop that reads a list, end the line with </dev/null, or
the command reads the rest of the list.

Exit codes:
  The command's own one, whatever it is. A command that a signal ended has 128 and the signal's number.
  When anyrig fails it is one of its own, from 10 to 99, as anyrig --help lists them. 42 says that the
  connection broke while the command ran, so nobody knows how it ends. In place of 1 and 2, which most
  programs use themselves, it is 125.
  A command can end with one of these too. With --json the answer says which it was: ok is true when the
  command ran to its end, whatever its code.";

/// What a person needs to know before a server is started for one command.
const JOB: &str = "\
The server ends whatever happens: after the command, also when it failed, and after Ctrl+C or a closed
terminal, which bring nothing back. When anyrig itself is killed, the background service ends the server, or the
next command that changes something, and else the server ends by itself as every other one.
Results come back before that, also those of a command that failed. When they cannot be brought back, the
server stays up until its own end, so that nothing is lost that was paid for. anyrig then says how to fetch
them and how to end it, and exits with a code of its own.

The exit codes are those of anyrig exec: the command's own one, or 10 to 99 and 125 when anyrig fails.
What it would cost, and what a program needs first: anyrig up --help";

/// What a person needs to know before the numbers are read.
const SAMPLES: &str = "\
They are kept when anyrig exec or anyrig run gets --sample: one a second, for as long as the command runs. The
server itself is looked at, so whatever else runs there counts too.
  Nothing is installed on the server. It needs Linux, and its GPUs count when nvidia-smi is there.
  CPU and GPU are a share of all cores and of all GPUs, so they are never more than 100 %.
  A second that nobody saw is shown as such, and never as a number.
  A run of more than two hours keeps one sample for every 2 seconds, then for every 4, and so on. What is in use
  is then the most of that time, and all else the average.";

/// What a person needs to know before they go past anyrig.
const RAW: &str = "\
It runs the provider's own program, such as aws, with the profile and the region of the account in config.toml.
Keys and profiles that this shell has set for that program do not reach it.

A command that starts a server is refused, because nothing would end that server: anyrig up starts one that ends
by itself. Where anyrig cannot tell what a command does, it is refused as well. --force runs both.

Exit codes:
  The program's own one. When anyrig fails or refuses it is one of its own, from 10 to 99, as anyrig --help
  lists them, and 125 in place of 1 and 2.";
/// What a person needs to know before they add a server of their own.
const OWN: &str = "\
anyrig neither starts nor ends your own server, and it has no end and no cap. push, pull, exec, ssh and
forward work on it as on a rented one.

The address is user@host or user@host:port. anyrig never reads or changes ~/.ssh/config, so a name from there
does not work. --key names your private key by its path. Only ssh opens that file. Without --key ssh asks
your agent. Nothing ever asks for a password.

The first time, anyrig shows the host key of the server, and you compare it on the server itself:
  ssh-keygen -l -f /etc/ssh/ssh_host_ed25519_key.pub
When the server shows another one later, nothing is sent to it until you confirm the new one:
  anyrig server confirm homelab

A server in a private network, such as Tailscale or WireGuard, is reached by its address there. One behind
another own server takes --via <that one>. A server that opens the way itself keeps this running, and is then
added as <user>@127.0.0.1:<port> with --via <meeting server>:
  ssh -N -o ExitOnForwardFailure=yes -R 127.0.0.1:<port>:127.0.0.1:22 <user>@<meeting server>

A Mac needs Remote Login: System Settings, General, Sharing. \"Allow full disk access for remote users\" is
only needed for folders such as the desktop, and the folder of anyrig needs it not.";
/// What a person needs to know before a job is left alone.
const JOBS: &str = "\
Which one to use:
  anyrig run            stays with the command, brings its files back, and ends the server at once
  anyrig jobs start     leaves the command on a server of its own, and you can close this computer
  anyrig exec --background
                        leaves it on a server that runs already, also on one of your own

  anyrig jobs start --type g5.xlarge --capacity any --for 4h --push . --save checkpoints --save-to runs \\
    --max-usd 20 --within 12h --pull out --end -- python train.py
  anyrig exec demo --background --pull out --end -- python train.py

The output of a job lies on its server until this computer looks. The background service does that by itself while
this computer is on, and brings the output and the files here. Each byte comes once, and the end is checked. With
--results-to they go to a bucket without this computer.

A job goes on with another server only with --max-usd and --within. Then the command runs again, from its last
save, which it finds in its folder, with the number in ANYRIG_SAVED. Its servers run one after another. Each start
asks the caps and the quotas again, and gets what is left of --max-usd at most. A spot server that is gone counts
with its price on demand until its real cost is known. After three starts in a row on which the job did not run,
nothing more is started.
It goes on only when somebody saw it run until its server went, so that a finished one is never run twice. While
this computer is off, only the bucket of --save-to can say that. Otherwise the job is lost: anyrig cannot tell
whether it had ended.

A server ends by itself at its --for, also in the middle of a job. A job that was stopped, or that ended by itself,
never begins again. The saves of one that did not end well stay until the date of their bucket:
  anyrig jobs saves <job>
  anyrig jobs fetch <job> --into ./saved

anyrig jobs wait ends with the job's own exit code, or with 58 when the job is lost.";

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
                "push" => format!("\n\n{PUSH}"),
                "pull" => format!("\n\n{PULL}"),
                "exec" => format!("\n\n{CODES}"),
                "samples" => format!("\n\n{SAMPLES}"),
                "run" => format!("\n\n{JOB}"),
                "cli" => format!("\n\n{RAW}"),
                "server" => format!("\n\n{OWN}"),
                "jobs" => format!("\n\n{JOBS}"),
                "fleets" => format!("\n\n{FLEETS}"),
                "pools" => format!("\n\n{POOLS}"),
                "models" => format!("\n\n{MODELS}"),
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
