//! `anyrig cost`: what past servers and kept things did cost whose records are damaged. A person looks it up at the provider and
//! has it written down here.

use std::{
    env,
    fmt::Write,
    io::{self, IsTerminal},
};

use anyrig_actions::{Engine, cost::Unsaid, given};
use anyrig_base::home::Home;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    words::clean,
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    ask::Consent,
    commands::PROVIDERS,
    output::{Answer, Output},
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Cost {
    /// The past server, bucket, snapshot or image, by the ID of its record. Without one, each whose cost is not known
    /// is listed
    #[arg(value_name = "ID", value_parser = given::word, requires = "dollars")]
    id: Option<String>,
    /// What the provider's own bill or console says that it did cost, in US dollars
    #[arg(value_name = "DOLLARS", value_parser = given::dollars)]
    dollars: Option<Usd>,
}

/// The past servers, buckets, snapshots and images whose own records do not say what they did cost.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Costs {
    pub(crate) servers: Vec<Unsaid>,
}

pub(crate) fn run(cost: &Cost, output: Output) -> Result<(), Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let (Some(id), Some(amount)) = (&cost.id, cost.dollars) else {
        return output.answer(&Costs {
            servers: engine.unsaid()?,
        });
    };
    // It opens the caps again, so no program may do it by itself.
    if output.json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(Refusal::new(
            Cause::Usage,
            "Only a person can say what a server did cost, because the caps count on it",
            format!("Run it in a terminal, where it can ask: anyrig cost {id} <dollars>"),
        ));
    }
    let its = engine.may_say(id, amount)?;
    let server = its.provider_id.as_deref().unwrap_or("not known");
    let what = if its.is_kept {
        "Kept thing     "
    } else {
        "Server         "
    };
    output.print(&format!(
        "{what}{} at {}, account {}\nIt did cost    {amount}, as you read it in the provider's own \
         bill\nWritten down   with your name and the time. The caps count it, and it is never lowered again",
        clean(server),
        clean(anyrig_providers::title(&its.provider)),
        clean(&its.account),
    ));
    Consent::Ask.ask("Write it down?", "nothing was written down")?;
    engine.say(id, amount, &somebody())?;
    output.answer(&Written { amount })
}

/// The person's name on this computer.
fn somebody() -> String {
    let named = ["USER", "LOGNAME"]
        .into_iter()
        .find_map(|name| env::var(name).ok());
    named
        .map(|name| clean(&name))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("user {}", rustix::process::getuid().as_raw()))
}

#[derive(Serialize)]
struct Written {
    amount: Usd,
}

impl Answer for Written {
    fn text(&self) -> String {
        format!(
            "{} is written down. See what is left of the caps: anyrig tui spending/limits",
            self.amount
        )
    }
}

impl Answer for Costs {
    fn text(&self) -> String {
        if self.servers.is_empty() {
            return "The cost of everything past is known.\n".to_owned();
        }
        let row = |one: &Unsaid| {
            let said = one.said.last().map(|its| {
                format!(
                    "{}, said by {} on {}",
                    its.amount,
                    its.by,
                    its.at.strftime("%Y-%m-%d")
                )
            });
            [
                clean(one.provider_id.as_deref().unwrap_or("not known")),
                clean(&one.account),
                one.until.map_or_else(
                    || "not known".to_owned(),
                    |at| at.strftime("%Y-%m-%d").to_string(),
                ),
                said.unwrap_or_else(|| "not known".to_owned()),
                clean(&one.id),
            ]
        };
        let columns = [
            ("At the provider", false),
            ("Account", false),
            ("Ended by", false),
            ("Cost", false),
            ("ID", false),
        ];
        let mut text = table(columns, &self.servers.iter().map(row).collect::<Vec<_>>());
        if self
            .servers
            .iter()
            .any(|one| one.said.is_empty() && !one.is_newer)
        {
            let _ = write!(
                text,
                "\nLook for it in the provider's own bill, and write down what it did cost:\n  anyrig \
                 cost <ID> <dollars>\n"
            );
        }
        text
    }
}
