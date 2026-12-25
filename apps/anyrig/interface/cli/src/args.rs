//! The words the program understands.

use std::fmt::Write;

use anyrig_types::cause::Cause;
use clap::{Parser, Subcommand};

use crate::commands::{
    bucket::Bucket, choose::Choose, clean::Clean, cli::Cli, cost::Cost, credits::Credits,
    down::Down, exec::Exec, extend::Extend, fleets::Fleets, forward::Forward, history::History,
    image::Image, jobs::JobsArgs, login::Login, models::Models, pools::Pools, prices::Prices,
    ps::Ps, pull::Pull, push::Push, quotas::Of, regions::Regions, registry::Command as Registry,
    report::Report, run::Run, samples::Samples, server::Server, service::ServiceCommand,
    snapshot::Snapshot, ssh::Ssh, status::Status, stop::Stop, types::Types, unblock::Unblock,
    up::Up, usage::Usage,
};

#[derive(Debug, Parser)]
#[command(
    name = "anyrig",
    about = "Compute from anywhere, that never bills past its limit",
    disable_version_flag = true,
    after_long_help = exit_codes()
)]
pub(crate) struct Args {
    /// Answer in JSON, ask nothing, and print nothing else on the output
    #[arg(long, global = true)]
    pub(crate) json: bool,
    /// Print the version. With --json, also the versions of the JSON answers this anyrig speaks
    #[arg(short = 'V', long)]
    pub(crate) version: bool,
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Start a server that ends by itself. It shows the price first, and asks
    Up(Box<Up>),
    /// List the open servers. It reads this computer's own records and changes nothing
    Ps(Ps),
    /// Let a server run longer. It shows what that adds, and asks
    Extend(Extend),
    /// End a server now, and wait until its provider says that it is gone
    Down(Down),
    /// Start many servers of one kind as one fleet, spread work over them, and end them together
    Fleets(Fleets),
    /// Keep servers ready, so that work begins in seconds. It lists the pools, and turns one on or off
    Pools(Pools),
    /// Keep a model answering on a rented GPU, and reach it from this computer only
    Models(Models),
    /// Copy a folder to a server. No .env file goes, and only a whole copy is used
    Push(Push),
    /// Copy a folder or a file from a server to a new place here
    Pull(Pull),
    /// Open a shell on a server, until you leave it. It says when the server ends soon
    Ssh(Ssh),
    /// Run one command on a server. It prints what the command prints, and ends with its exit code
    Exec(Exec),
    /// Run one command on a server of its own, and stay until it is done: start it, push, run, pull, and end it
    /// whatever happens. For work that goes on without this terminal: anyrig jobs start
    Run(Box<Run>),
    /// Work that goes on alone, also when this computer is off. Start a job, see, follow, wait for or stop it
    #[command(alias = "job")]
    Jobs(JobsArgs),
    /// End a command that was left running on a server, with everything it started. It asks first
    Stop(Stop),
    /// Reach a port inside a server from this computer, until you stop it with Ctrl+C
    Forward(Forward),
    /// Add, list and check your own servers. anyrig neither starts nor ends them
    #[command(subcommand)]
    Server(Server),
    /// Delete the folders that pushes made on your own server. It shows them first, and asks
    Clean(Clean),
    /// List past servers, and what was run on them and copied
    History(History),
    /// Show what a server did while a command ran on it: CPU, memory, disks, network and GPUs
    Samples(Samples),
    /// Show what was spent, what the providers bill, and what costs money although no server runs
    Cost(Cost),
    /// Show how busy the open servers are and which do nothing, or what a run used and what would have done
    Usage(Usage),
    /// Show whether anyrig is ready: its home, each account's login and rights, and what is wrong
    Status(Status),
    /// Sign in at a provider, with its own program, in this terminal. anyrig never sees or keeps the login
    Login(Login),
    /// Say that you looked at an account which its provider may have blocked, so that anyrig starts something there again
    Unblock(Unblock),
    /// List the types of server your accounts can have, the cheapest first
    Types(Types),
    /// Say which machine fits a job best, over all accounts, and why. It starts nothing
    Choose(Box<Choose>),
    /// List the regions of your accounts, which are turned on, and what is known of the types there
    Regions(Regions),
    /// Show what a type of server cost over the last 30 days
    Prices(Prices),
    /// Run the provider's own command line with an account of yours. It starts no server unless you force it
    Cli(Cli),
    /// Show how many servers each account may have at once, and how many it has
    Quotas(Of),
    /// List what your accounts have paid for already, such as savings plans. anyrig never buys any
    Reserved(Of),
    /// Keep files in buckets of your own accounts, and copy them to servers and back
    #[command(subcommand)]
    Bucket(Bucket),
    /// Keep the disk of a server, to go on from it later
    #[command(subcommand)]
    Snapshot(Snapshot),
    /// Build disks with your tools on them, so that a start needs no setup
    #[command(subcommand)]
    Image(Image),
    /// See what the container images of your accounts take up
    #[command(subcommand)]
    Registry(Registry),
    /// Show what credit each account has left and when it expires, or type one in
    Credits(Credits),
    /// Show where the time and the money went, or write it to a file
    Report(Report),
    /// Look at the settings
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Open the terminal UI. The same as anyrig with no command
    Tui {
        /// The page to open, such as servers, spending/limits or settings
        #[arg(default_value = "overview", hide_default_value = true)]
        page: String,
    },
    /// Open the web page in your browser, signed in. The background service answers it
    Web {
        /// The port to answer on. Any free one when left out
        #[arg(long)]
        port: Option<u16>,
    },
    /// Show whether the background service runs and what it does. It watches while no terminal is open
    Service {
        #[command(subcommand)]
        command: Option<ServiceCommand>,
    },
    /// Answer the web page from this terminal, until you stop it with Ctrl+C
    Serve {
        /// The port to answer on. Any free one when left out
        #[arg(long, default_value_t = 0, hide_default_value = true)]
        port: u16,
        /// Where the page is, when another program serves it, such as the web app's own dev server
        #[arg(long, value_name = "ADDRESS", hide = true)]
        page: Option<String>,
    },
    /// Bring anyrig to the newest release
    Update {
        /// Go to this version and stay at it
        #[arg(long, value_name = "VERSION", conflicts_with = "unpin")]
        pin: Option<String>,
        /// Stop staying at one version, and go to the newest
        #[arg(long)]
        unpin: bool,
    },
    /// Remove the program. It keeps your settings and records, and refuses while a server still runs
    Uninstall {
        /// Also delete the settings, the records and this computer's key. They cannot be brought back
        #[arg(long)]
        purge: bool,
    },
    /// Look for a newer release and remember it
    #[command(hide = true)]
    Look,
}

#[derive(Debug, Subcommand)]
pub(crate) enum ConfigCommand {
    /// Every setting in force, and the line it came from
    Show,
}

/// The exit codes, for `--help`. Scripts branch on them.
fn exit_codes() -> String {
    let mut text = "Exit codes:\n   0  Done.\n".to_owned();
    for cause in Cause::ALL {
        let _ = writeln!(
            text,
            "  {:>2}  {} ({})",
            cause.exit_code(),
            cause.meaning(),
            cause.name()
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_fit_together_and_the_help_lists_every_exit_code() {
        let mut command = crate::help::command();
        let help = command.render_long_help().to_string();
        for cause in Cause::ALL {
            assert!(help.contains(cause.name()), "{}", cause.name());
        }
    }
}
