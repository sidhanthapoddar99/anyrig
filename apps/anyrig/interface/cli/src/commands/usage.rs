//! `anyrig usage`: how busy the open servers are, or what one run used. It ends nothing, and it opens a
//! connection only with `--look`.

use anyrig_actions::{Engine, find, given};
use anyrig_store::Row;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    record::Body,
    words::{clean, cost, price, span},
};
use anyrig_usage::{
    Asked, ask,
    view::{HourView, Idling, RunReport, ServerUse, ServersUse},
};
use jiff::SignedDuration;

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output},
    table::{facts, table},
};

#[derive(Debug, clap::Args)]
pub(crate) struct Usage {
    /// A server by its name or its ID, or a run by its ID. Every open server when left out
    #[arg(value_name = "SERVER|RUN", value_parser = given::word)]
    what: Option<String>,
    /// Only the servers that do nothing
    #[arg(long, conflicts_with = "what")]
    idle: bool,
    /// Look at the servers now, which takes a few seconds. For a run, ask its provider for today's prices
    #[arg(long)]
    look: bool,
}

/// What a word on the command line means.
enum Meant {
    Server(RecordId),
    Run(RecordId),
}

pub(crate) fn run(usage: &Usage, output: Output) -> Result<(), Refusal> {
    let inventory = super::inventory()?;
    let server = match usage.what.as_deref().map(meant).transpose()? {
        Some(Meant::Run(id)) => {
            return output.answer(&ask::run(PROVIDERS, inventory.home(), &id, usage.look)?);
        }
        Some(Meant::Server(id)) => Some(id),
        None => None,
    };
    let asked = Asked {
        server,
        idle: usage.idle,
    };
    output.answer(&ask::servers(PROVIDERS, &inventory, &asked, usage.look)?)
}

/// A run has no name of its own that is sure to be one, so only its ID means it.
fn meant(word: &str) -> Result<Meant, Refusal> {
    let engine = Engine::to_look(PROVIDERS, super::inventory()?.home().clone())?;
    if let Ok(id) = word.parse::<RecordId>()
        && let Some(Row::Sound(record)) = engine.store.get(&id)?
        && matches!(record.body, Body::Run(_))
    {
        return Ok(Meant::Run(id));
    }
    find::one(&engine, word).map(|server| Meant::Server(server.id))
}

/// The servers with their load. Without `with_price` it stands under a table that has the prices.
pub(crate) fn list(servers: &[ServerUse], with_price: bool) -> String {
    let row = |one: &ServerUse| {
        [
            one.name.clone(),
            one.stands.word.clone(),
            one.words.cpu.clone(),
            one.words.memory.clone(),
            one.words.disk.clone(),
            one.words.gpu.clone(),
            one.words.network.clone(),
            one.words.looked.clone(),
        ]
    };
    let columns = [
        ("Name", false),
        ("Use", false),
        ("CPU", false),
        ("Memory", false),
        ("Disk", false),
        ("GPU", false),
        ("Network", false),
        ("Looked", true),
    ];
    let rows: Vec<_> = servers.iter().map(row).collect();
    if !with_price {
        return table(columns, &rows);
    }
    let [name, stands, cpu, memory, disk, gpu, network, looked] = columns;
    let price_of = |(row, one): ([String; 8], &ServerUse)| {
        let [name, stands, cpu, memory, disk, gpu, network, looked] = row;
        let hour = price(one.price_per_hour);
        [name, stands, hour, cpu, memory, disk, gpu, network, looked]
    };
    let rows: Vec<_> = rows.into_iter().zip(servers).map(price_of).collect();
    let columns = [
        name,
        stands,
        ("Price", true),
        cpu,
        memory,
        disk,
        gpu,
        network,
        looked,
    ];
    table(columns, &rows)
}

impl Answer for ServersUse {
    fn text(&self) -> String {
        let mut text = match self.servers.as_slice() {
            [] => String::new(),
            [one] => one_server(one),
            all => list(all, true),
        };
        for server in &self.servers {
            if let Some(since) = server.silent_since {
                let silent = span(self.read_at.duration_since(since));
                let why = server.silent_why.as_deref().unwrap_or_default();
                text += &format!(
                    "\n{} gives no answer since {silent}. {}\n",
                    clean(&server.name),
                    clean(why)
                );
            }
            if let Some((cost_of, fix)) = server.idle_cost.zip(server.stands.fix.as_ref()) {
                text += &format!(
                    "\n{} does nothing and cost {} meanwhile. End it: {fix}\n",
                    clean(&server.name),
                    cost(cost_of)
                );
            }
        }
        if let Some(hint) = &self.hint {
            let line = if text.is_empty() { "" } else { "\n" };
            text += &format!("{line}{hint}\n");
        }
        text
    }
}

fn one_server(one: &ServerUse) -> String {
    let mut lines = vec![
        ("Server", format!("{} ({})", one.name, one.server)),
        ("Type", one.server_type.clone()),
        ("Price", price(one.price_per_hour)),
        ("Use", one.stands.word.clone()),
    ];
    if let Some(why) = &one.stands.why {
        lines.push(("Because", why.clone()));
    }
    let words = &one.words;
    lines.extend([
        ("CPU", words.cpu.clone()),
        ("Memory", words.memory.clone()),
        ("Disk", words.disk.clone()),
        ("GPU", words.gpu.clone()),
        ("Network", words.network.clone()),
        ("Looked", words.looked.clone()),
    ]);
    if let Some(Idling { seconds, cost: its }) = one.idle_in_all {
        let time = SignedDuration::from_secs(i64::try_from(seconds).unwrap_or(i64::MAX));
        let its = its.map_or_else(|| "not known".to_owned(), cost);
        lines.push(("Idle in all", format!("{}, which cost {its}", span(time))));
    }
    let mut text = facts(&lines);
    if !one.hours.is_empty() {
        text += &format!("\nThe last 24 hours, in UTC:\n{}", hours(&one.hours));
    }
    for what in &one.not_known {
        text += &format!("\nNot known: {what}\n");
    }
    text
}

fn hours(hours: &[HourView]) -> String {
    let share =
        |its: Option<f64>| its.map_or_else(|| "not known".to_owned(), |its| format!("{its:.0}%"));
    let row = |one: &HourView| {
        let minutes = |seconds: u32| span(SignedDuration::from_secs(seconds.into()));
        [
            one.hour.strftime("%-d %b %H:%M").to_string(),
            share(one.cpu_percent),
            share(one.memory_percent),
            share(one.gpu_percent),
            minutes(one.idle_seconds),
            minutes(one.seconds_seen),
        ]
    };
    let columns = [
        ("Hour", false),
        ("CPU", true),
        ("Memory", true),
        ("GPU", true),
        ("Idle", true),
        ("Seen", true),
    ];
    table(columns, &hours.iter().map(row).collect::<Vec<_>>())
}

impl Answer for RunReport {
    fn text(&self) -> String {
        let server = self
            .server_name
            .clone()
            .unwrap_or_else(|| self.server.to_string());
        let mut lines = vec![("Command", self.command.join(" ")), ("On", server)];
        let its = self.facts.iter();
        lines.extend(its.map(|fact| (fact.name, fact.value.clone())));
        let mut text = facts(&lines);
        if let Some(advice) = &self.advice {
            text += &format!("\n{}\n", clean(&advice.text));
            if advice.offer.is_none()
                && let Some(need) = &advice.need
            {
                text += &format!("See what fits: anyrig types --need {need}\n");
            }
            if advice.offer.is_none() && advice.prices_as_of.is_none() && advice.need.is_some() {
                text += "With today's prices: the same command with --look\n";
            }
        }
        if let Some(why) = &self.no_prices {
            text += &format!("\nThe prices of today are missing: {}\n", clean(why));
        }
        text
    }
}
