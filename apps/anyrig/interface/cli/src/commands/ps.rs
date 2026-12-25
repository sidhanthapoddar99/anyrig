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
    view::{Notice, Problem, RunView, ServerView, Snapshot},
};
use anyrig_types::{
    cause::Refusal,
    words::{cost, span},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::{PROVIDERS, everything},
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
    /// What needs a person. Empty when all is well.
    pub(crate) problems: Vec<Problem>,
    /// What a person should know in time, such as a credit that expires.
    pub(crate) notices: Vec<Notice>,
    /// With `--all`, what each account holds as its provider says, whoever started it.
    pub(crate) everything: Option<Vec<Holding>>,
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
    let Snapshot {
        read_at,
        mut servers,
        mut runs,
        open_servers,
        problems,
        notices,
        ..
    } = now;
    runs.retain(|run| run.is_own() && run.ended_at.is_none() && filter.is_empty());
    servers.retain(|server| server.open);
    let all = servers.len();
    servers.retain(|server| filter.takes(server));
    let everything = ps.all.then(|| {
        let home = Home::open()?;
        let config = Config::read(&home.config(), PROVIDERS.names)?;
        list(PROVIDERS, &home, &config, filter.account(), LIMIT)
    });
    output.answer(&Listed {
        everything: everything.transpose()?,
        others: all - servers.len(),
        read_at,
        servers,
        open_servers,
        own_runs: runs,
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
        if let Some(all) = &self.everything {
            text += &everything::text(all, self.read_at);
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
