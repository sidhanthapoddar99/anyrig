//! `anyrig ps`: the open servers, as this computer's own records say. With `--all` it also asks the providers
//! what stands on the accounts. It changes nothing.

use anyrig_actions::everything::{Holding, LIMIT, list};
use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_inventory::{
    standing::Standing,
    view::{Problem, ServerView, Snapshot},
};
use anyrig_types::{
    cause::Refusal,
    words::{clean, cost, price, span},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::{PROVIDERS, everything},
    filter::Filter,
    output::{Answer, Output, problems},
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Ps {
    #[command(flatten)]
    filter: Filter,
    /// Also ask the providers for everything on your accounts that can cost money, whoever started it
    #[arg(long, conflicts_with_all = ["labels", "project"])]
    all: bool,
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
    /// What needs a person. Empty when all is well.
    pub(crate) problems: Vec<Problem>,
    /// With `--all`, what each account holds as its provider says, whoever started it.
    pub(crate) everything: Option<Vec<Holding>>,
    /// How many can be read and do not fit what was asked for.
    #[serde(skip)]
    others: usize,
}

pub(crate) fn run(ps: &Ps, output: Output) -> Result<(), Refusal> {
    let filter = ps.filter.checked()?;
    let Snapshot {
        read_at,
        mut servers,
        open_servers,
        problems,
        ..
    } = super::inventory()?.read()?;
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
        problems,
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
        if let Some(all) = &self.everything {
            text += &everything::text(all, self.read_at);
        }
        text + &problems(&self.problems)
    }
}

fn row(server: &ServerView, now: Timestamp) -> [String; 10] {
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
        server.account_or_profile().to_owned(),
        span(now.duration_since(server.begin())),
        left,
        server
            .cost_so_far
            .map_or_else(|| "not known".to_owned(), cost),
        price(server.taking.now_per_hour.unwrap_or(server.price_per_hour)),
        if server.mine {
            "this computer".to_owned()
        } else {
            server.requester.to_string()
        },
        server.id.to_string(),
    ]
}
