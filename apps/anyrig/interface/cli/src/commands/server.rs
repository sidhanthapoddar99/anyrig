//! `anyrig server`: the person's own servers. anyrig neither starts nor ends them.

mod text;

use anyrig_actions::{
    Engine, given,
    own::{
        add::{self, Seen},
        check::{Trouble, check},
        forget::{self, Forgetting},
    },
};
use anyrig_base::home::Home;
use anyrig_config::OwnServer;
use anyrig_inventory::view::{OwnServerView, Problem, Snapshot};
use anyrig_types::{cause::Refusal, money::Usd, words::clean};
use clap::Subcommand;
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{ask::Consent, commands::PROVIDERS, output::Output, table::facts};

#[derive(Debug, Subcommand)]
pub(crate) enum Server {
    /// Add a server of your own by its address. It shows the server's host key first, and asks
    Add(Add),
    /// List your own servers as they last answered. It asks nobody
    List,
    /// Ask your own servers how they are, and whether commands that lost their connection still run
    Check {
        /// The servers, by name or ID. All of them when left out
        #[arg(value_name = "NAME", value_parser = given::word)]
        names: Vec<String>,
    },
    /// Confirm the host key of a server that you wrote into config.toml, or that has a new one
    Confirm {
        #[arg(value_name = "NAME", value_parser = given::word)]
        name: String,
        /// The host key that the server has to show, for a program that has nobody to ask
        #[arg(long, value_name = "SHA256:…")]
        host_key: Option<String>,
    },
    /// Take a server out of anyrig. Nothing on the server changes
    Forget {
        /// Its name, or its ID when it is not in config.toml any more
        #[arg(value_name = "NAME|ID", value_parser = given::word)]
        name: String,
        /// Forget it although commands that lost their connection may still run there. They go on
        #[arg(long)]
        leave_runs: bool,
        /// Do it without a question
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, clap::Args)]
pub(crate) struct Add {
    /// What you want to call it: letters, digits, dashes and underscores
    #[arg(value_name = "NAME", value_parser = given::word)]
    name: String,
    /// Where it answers. A name from your ssh settings is not read. An address in a private network, such as
    /// Tailscale or WireGuard, works like any other
    #[arg(value_name = "USER@HOST[:PORT]", value_parser = given::word)]
    address: String,
    /// Your private key that opens it, by its path. Only ssh reads that file. Without it ssh asks your agent
    #[arg(long, value_name = "FILE")]
    key: Option<String>,
    /// Reach it through this other own server
    #[arg(long, value_name = "NAME", conflicts_with = "tunnel")]
    via: Option<String>,
    /// Reach it through this program, for a server without an open port: cloudflared
    #[arg(long, value_name = "PROGRAM")]
    tunnel: Option<String>,
    /// The folder there under which anyrig works. The default is ~/anyrig-work
    #[arg(long, value_name = "DIR")]
    folder: Option<String>,
    /// What an hour of it costs you, in US dollars. Free when left out
    #[arg(long, value_name = "DOLLARS", value_parser = given::dollars)]
    cost: Option<Usd>,
    #[arg(long, value_name = "TEXT", value_parser = given::word)]
    description: Option<String>,
    /// The host key that the server has to show, for a program that has nobody to ask
    #[arg(long, value_name = "SHA256:…")]
    host_key: Option<String>,
}

/// The person's own servers.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Owned {
    #[schemars(with = "String")]
    pub(crate) read_at: Timestamp,
    /// In the order of their names. What one said about itself is as old as its `checked_at`.
    pub(crate) servers: Vec<OwnServerView>,
    /// What needs a person. A server that did not answer is one of them.
    pub(crate) problems: Vec<Problem>,
}

/// An own server that was taken out of anyrig.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Forgotten {
    pub(crate) name: String,
    /// The folders of anyrig that are still on it. Nothing when the server could not be asked.
    pub(crate) folders: Option<Vec<String>>,
}

pub(crate) fn run(server: &Server, output: Output) -> Result<(), Refusal> {
    match server {
        Server::Add(add) => run_add(add, output),
        Server::List => answer(&[], Vec::new(), output),
        Server::Check { names } => {
            let troubles = check(PROVIDERS, &Home::open()?, names)?;
            answer(names, troubles, output)
        }
        Server::Confirm { name, host_key } => confirm(name, host_key.as_deref(), output),
        Server::Forget {
            name,
            leave_runs,
            yes,
        } => run_forget(name, *leave_runs, *yes, output),
    }
}

fn answer(names: &[String], troubles: Vec<Trouble>, output: Output) -> Result<(), Refusal> {
    let Snapshot {
        read_at,
        own_servers: mut servers,
        ..
    } = super::inventory()?.read()?;
    let is_meant = |one: &OwnServerView| {
        names.contains(&one.name)
            || one
                .id
                .as_ref()
                .is_some_and(|id| names.iter().any(|name| name == id.as_str()))
    };
    servers.retain(|one| names.is_empty() || is_meant(one));
    output.answer(&Owned {
        read_at,
        servers,
        problems: troubles.into_iter().map(|one| one.why.into()).collect(),
    })
}

/// The engine for a change of the file, so an error in the file stops it.
fn open() -> Result<Engine, Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    Engine::open(PROVIDERS, home, config)
}

fn run_add(add: &Add, output: Output) -> Result<(), Refusal> {
    let mut engine = open()?;
    let server = OwnServer {
        ssh: add.address.clone(),
        description: add.description.clone().unwrap_or_default(),
        usd_per_hour: add.cost,
        key: add.key.clone(),
        via: add.via.clone(),
        folder: add.folder.clone(),
        tunnel: add.tunnel.clone(),
    };
    let seen = anyrig_actions::run(add::look_at_new(&engine, &add.name, server))?;
    agree(&engine, &seen, add.host_key.as_deref(), output)?;
    keep_and_check(&mut engine, seen, output)
}

fn confirm(name: &str, host_key: Option<&str>, output: Output) -> Result<(), Refusal> {
    let mut engine = open()?;
    let seen = anyrig_actions::run(add::look_again(&engine, name))?;
    if seen.is_confirmed() {
        if !output.json {
            output.note("this host key was confirmed before, and it is still the same");
        }
    } else {
        agree(&engine, &seen, host_key, output)?;
    }
    keep_and_check(&mut engine, seen, output)
}

/// Shows the host key and waits for a yes. A program names the key instead, because nobody compares it there.
fn agree(engine: &Engine, seen: &Seen, given: Option<&str>, output: Output) -> Result<(), Refusal> {
    let agreed = if given.is_some() || Consent::of(false, output) != Ok(Consent::Ask) {
        seen.is_as_given(given)
    } else {
        output.print(&shown(seen));
        match &seen.before {
            None => Consent::Ask.ask(
                "Is this the host key of your server?",
                "nothing was sent to it and nothing was written",
            ),
            // Another key can be a new system, and it can be somebody else who answers there.
            Some(_) => Consent::type_name(&seen.name, "the old host key stays the confirmed one"),
        }
    };
    if agreed.is_err() {
        anyrig_actions::run(add::discard(engine, seen))?;
    }
    agreed
}

fn shown(seen: &Seen) -> String {
    let kind = seen.shows.key.split(' ').next().unwrap_or_default();
    let mut its = vec![
        ("Server", seen.name.clone()),
        ("Address", seen.server.ssh.clone()),
        ("Host key", format!("{} ({kind})", seen.shows.fingerprint)),
    ];
    if let Some(before) = &seen.before {
        its.push(("Confirmed before", before.fingerprint.clone()));
    }
    let warning = if seen.before.is_some() {
        "\nIt shows ANOTHER host key than before. That is right after a new system was installed there. \
         Otherwise\nsomebody else may answer at this address.\n"
    } else {
        ""
    };
    let file = match kind {
        "ssh-rsa" => "ssh_host_rsa_key.pub",
        kind if kind.starts_with("ecdsa") => "ssh_host_ecdsa_key.pub",
        _ => "ssh_host_ed25519_key.pub",
    };
    format!(
        "{}{warning}\nCompare it on the server itself, not over this connection:\n  ssh-keygen -l -f \
         /etc/ssh/{file}\n",
        facts(&its)
    )
}

/// Writes it down, logs in once and asks how it is. A login that fails keeps the entry, because the person may
/// have to add a key there first.
fn keep_and_check(engine: &mut Engine, seen: Seen, output: Output) -> Result<(), Refusal> {
    let name = seen.name.clone();
    anyrig_actions::run(add::keep(engine, seen))?;
    if !output.json {
        output.note(&format!(
            "{} is in anyrig now. Logging in once",
            clean(&name)
        ));
    }
    let names = [name];
    let troubles = check(PROVIDERS, &engine.home, &names)?;
    answer(&names, troubles, output)
}

fn run_forget(word: &str, leave_runs: bool, yes: bool, output: Output) -> Result<(), Refusal> {
    let consent = Consent::of(yes, output)?;
    let mut engine = open()?;
    let forgetting = anyrig_actions::run(forget::plan(&engine, word, leave_runs))?;
    if !output.json {
        output.print(&planned(&forgetting));
        consent.ask("Forget it?", "it stays in anyrig")?;
    }
    anyrig_actions::run(forget::forget(&mut engine, &forgetting))?;
    output.answer(&Forgotten {
        name: forgetting.name,
        folders: forgetting.folders,
    })
}

fn planned(forgetting: &Forgetting) -> String {
    let ssh = forgetting.ssh.clone();
    let open = if forgetting.leaves_runs {
        "those that lost their connection may still run there, and they go on"
    } else {
        "none"
    };
    let folders = match &forgetting.folders {
        _ if forgetting.record.is_none() && forgetting.damaged.is_none() => {
            "none, because nothing was ever sent to it".to_owned()
        }
        None => "not known, because the server could not be asked".to_owned(),
        Some(folders) if folders.is_empty() => "none".to_owned(),
        Some(folders) => format!(
            "{}. To delete them first: anyrig clean {}",
            folders.join(", "),
            forgetting.name
        ),
    };
    facts(&[
        ("This forgets", forgetting.name.clone()),
        (
            "Address",
            ssh.unwrap_or_else(|| "not in config.toml any more".to_owned()),
        ),
        ("Open commands", open.to_owned()),
        ("Folders that stay there", folders),
        ("Your login key", "stays as it is".to_owned()),
    ])
}
