//! `anyrig ps`: the open servers, as this computer's own records say. With `--all` it also asks the providers
//! what stands on the accounts. It changes nothing.

use anyrig_actions::{
    everything::{Holding, LIMIT, list},
    own::check::check,
};
use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_inventory::{
    standing::Standing,
    view::{Notice, Problem, RunView, ServerView, Snapshot, WaitingView},
};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    server::Capacity,
    words::{clean, cost, span},
};
use anyrig_usage::{Asked, of_servers, view::ServerUse};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::{PROVIDERS, everything, usage},
    filter::Filter,
    output::{Answer, Output, notices, problems},
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Ps {
    #[command(flatten)]
    filter: Filter,
    /// Also ask the providers for everything on your accounts that can cost money, whoever started it
    #[arg(long, conflicts_with_all = ["labels", "project"])]
    all: bool,
    /// Also ask your own servers whether the commands of anyrig that are open there still run
    #[arg(long, conflicts_with_all = ["labels", "project"])]
    check: bool,
    /// Also show how busy each one is, as far as anybody looked. Take a look now: anyrig usage --look
    #[arg(long = "use")]
    with_use: bool,
}

/// The open servers.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Listed {
    #[schemars(with = "String")]
    pub(crate) read_at: Timestamp,
    /// The one that ends soonest first.
    pub(crate) servers: Vec<ServerView>,
    /// How many may still cost money on this computer, whatever was asked for. When it is more than all the
    /// servers, some cannot be read, and `problems` says which.
    pub(crate) open_servers: usize,
    /// The commands of anyrig that are open on the person's own servers, newest first. Those servers have no end
    /// and no provider bills them, so they are not in `servers`. Empty when only some servers were asked for.
    pub(crate) own_runs: Vec<RunView>,
    /// What the servers cost that wait in a pool, for each pool. They are among the servers.
    pub(crate) waiting: Vec<WaitingView>,
    /// What is kept without a server and what it costs in a month. Nothing when nothing is kept.
    pub(crate) kept: Option<String>,
    /// What needs a person. Empty when all is well.
    pub(crate) problems: Vec<Problem>,
    /// With `--all`, what each account holds as its provider says, whoever started it.
    pub(crate) everything: Option<Vec<Holding>>,
    /// With `--use`, how busy each of the servers is.
    pub(crate) usage: Option<Vec<ServerUse>>,
    /// What a person may want to know although nothing is wrong, such as a server that does nothing or a credit that
    /// expires.
    pub(crate) notices: Vec<Notice>,
    /// How many can be read and do not fit what was asked for.
    #[serde(skip)]
    others: usize,
}

pub(crate) fn run(ps: &Ps, output: Output) -> Result<(), Refusal> {
    let filter = ps.filter.checked()?;
    let inventory = super::inventory()?;
    let mut now = inventory.read()?;
    if ps.check {
        let with_runs = now.own_servers.iter().filter(|one| one.open_runs > 0);
        let names: Vec<_> = with_runs.map(|one| one.name.clone()).collect();
        // No name at all would ask every one of them.
        if !names.is_empty() {
            let troubles = check(PROVIDERS, inventory.home(), &names)?;
            now = inventory.read()?;
            now.problems
                .extend(troubles.into_iter().map(|one| one.why.into()));
        }
    }
    let usage = ps.with_use.then(|| {
        let all = of_servers(inventory.home(), &now, &Asked::default());
        all.map(|all| all.servers)
    });
    let mut usage = usage.transpose()?;
    let kept = now.kept_text();
    let Snapshot {
        read_at,
        mut servers,
        mut runs,
        open_servers,
        problems,
        mut notices,
        waiting,
        ..
    } = now;
    runs.retain(|run| run.is_own() && run.ended_at.is_none() && filter.is_empty());
    servers.retain(|server| server.open);
    let all = servers.len();
    servers.retain(|server| filter.takes(server));
    let is_listed = |id: &RecordId| servers.iter().any(|server| server.id == *id);
    notices.retain(|notice| notice.server.as_ref().is_none_or(is_listed));
    if let Some(usage) = &mut usage {
        usage.retain(|one| is_listed(&one.server));
    }
    let everything = ps.all.then(|| {
        let home = Home::open()?;
        let config = Config::read(&home.config(), PROVIDERS.names)?;
        list(PROVIDERS, &home, &config, filter.account(), LIMIT)
    });
    output.answer(&Listed {
        everything: everything.transpose()?,
        usage,
        others: all - servers.len(),
        read_at,
        servers,
        open_servers,
        own_runs: runs,
        waiting: if filter.is_empty() {
            waiting
        } else {
            Vec::new()
        },
        kept,
        problems,
        notices,
    })
}

impl Answer for Listed {
    fn text(&self) -> String {
        let mut text = if self.open_servers == 0 {
            "No server is open.\n".to_owned()
        } else if self.servers.is_empty() {
            String::new()
        } else {
            let columns = [
                ("Name", false),
                ("State", false),
                ("Type", false),
                ("Provider", false),
                ("Account", false),
                ("Age", true),
                ("Time left", true),
                ("Cost so far", true),
                ("Price", true),
                ("Asked by", false),
                ("ID", false),
            ];
            let rows: Vec<_> = self
                .servers
                .iter()
                .map(|one| row(one, self.read_at))
                .collect();
            table(columns, &rows)
        };
        for one in &self.servers {
            if let Some(at) = one.taking.notice {
                let left = at.duration_since(self.read_at);
                let when = if left.is_positive() {
                    format!("in {}", span(left))
                } else {
                    "now".to_owned()
                };
                text.push_str(&format!(
                    "\nIts provider takes {} back {when}. What runs on it ends with it.\n",
                    clean(&one.name)
                ));
            }
        }
        let silent = self
            .servers
            .iter()
            .filter(|one| one.capacity == Capacity::Spot && one.taking.gives_notice == Some(false));
        let silent: Vec<_> = silent.map(|one| clean(&one.name)).collect();
        if !silent.is_empty() {
            text.push_str(&format!(
                "\nNo warning comes before the provider takes this back: {}\n",
                silent.join(", ")
            ));
        }
        let mut say = |many: usize, what: &str| {
            if many > 0 {
                let line = if text.is_empty() { "" } else { "\n" };
                text.push_str(&format!("{line}{what}: {many}.\n"));
            }
        };
        say(
            self.others,
            "Open servers that do not fit what was asked for",
        );
        let unreadable = self
            .open_servers
            .saturating_sub(self.servers.len() + self.others);
        say(
            unreadable,
            "Open servers whose records cannot be read, named below",
        );
        if !self.own_runs.is_empty() {
            text += &self.own();
        }
        for one in &self.waiting {
            text += &format!(
                "\n{}. Turn it off: anyrig pools off {}\n",
                one.text,
                clean(&one.pool)
            );
        }
        if let Some(kept) = &self.kept {
            text += &format!(
                "\nStill billing without a server: {kept}. All that bills: anyrig cost --still-billing\n"
            );
        }
        if let Some(all) = &self.everything {
            text += &everything::text(all, self.read_at);
        }
        if let Some(usage) = self.usage.as_ref().filter(|all| !all.is_empty()) {
            text += &format!("\n{}", usage::list(usage, false));
        }
        text + &notices(&self.notices) + &problems(&self.problems)
    }
}

impl Listed {
    /// What runs on the person's own servers, apart from what a provider bills.
    fn own(&self) -> String {
        let row = |one: &RunView| {
            let state = if one.is_followed() {
                "● running"
            } else {
                "? may still run"
            };
            let left = match one.ends_at {
                None => "no limit".to_owned(),
                Some(end) if end <= self.read_at => "none".to_owned(),
                Some(end) => span(end.duration_since(self.read_at)),
            };
            [
                one.server_name
                    .clone()
                    .unwrap_or_else(|| one.server.to_string()),
                one.provider.clone(),
                state.to_owned(),
                span(self.read_at.duration_since(one.started_at)),
                left,
                one.cost.map_or_else(|| "not known".to_owned(), cost),
                one.command.join(" "),
                one.id.to_string(),
            ]
        };
        let columns = [
            ("On", false),
            ("Provider", false),
            ("State", false),
            ("Age", true),
            ("Time left", true),
            ("Own cost", true),
            ("Command", false),
            ("Run", false),
        ];
        let rows: Vec<_> = self.own_runs.iter().map(row).collect();
        format!("\nOn your own servers:\n{}", table(columns, &rows))
    }
}

fn row(server: &ServerView, now: Timestamp) -> [String; 11] {
    let standing = Standing::of(server, now);
    let left = match server.proved_end {
        None => "not proved".to_owned(),
        Some(end) if end <= now => "none".to_owned(),
        Some(end) => span(end.duration_since(now)),
    };
    [
        server.name.clone(),
        standing.word().to_owned(),
        server.server_type.clone(),
        server.provider.clone(),
        server.account_or_profile().to_owned(),
        span(now.duration_since(server.begin())),
        left,
        server
            .cost
            .clone()
            .unwrap_or_else(|| "not known".to_owned()),
        server.price.clone(),
        if server.mine {
            "this computer".to_owned()
        } else {
            server.requester.to_string()
        },
        server.id.to_string(),
    ]
}
