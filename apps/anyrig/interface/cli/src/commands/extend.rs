//! `anyrig extend`: a later end for a server that runs.

use anyrig_base::{home::Home, proof::Proof};
use anyrig_config::Config;
use anyrig_lifecycle::Longer;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    words::{Times, clean, cost, price, span},
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    ask::Consent,
    engine::{self, CapLeft, Engine, caps},
    find, given,
    output::{Answer, Output},
    signals,
    table::facts,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Extend {
    /// The server's name or its ID
    #[arg(value_name = "NAME|ID", value_parser = given::word)]
    server: String,
    /// How much later than now planned it ends by itself: 1h, or 30m
    #[arg(long = "for", value_name = "TIME", value_parser = given::time)]
    time: SignedDuration,
    /// Show the new end and what it adds, and change nothing
    #[arg(long)]
    dry_run: bool,
    /// Do it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

/// A server with a later end.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Extended {
    /// True when it was only shown what would happen, and nothing was changed.
    pub(crate) planned: bool,
    pub(crate) id: RecordId,
    pub(crate) name: String,
    /// The end it had proved before.
    #[schemars(with = "String")]
    pub(crate) old_end: Timestamp,
    /// The end that it was read back to hold. In a plan, the end it would be asked for.
    #[schemars(with = "String")]
    pub(crate) new_end: Timestamp,
    pub(crate) price_per_hour: Usd,
    /// How much more is set aside for it.
    pub(crate) adds: Usd,
    /// The most it can cost until the new end, all that it has cost already included.
    pub(crate) most_it_can_cost: Usd,
    /// What is left of each cap that covers it.
    pub(crate) caps: Vec<CapLeft>,
    #[serde(skip)]
    view: View,
}

/// What only a person's text needs.
#[derive(Debug)]
struct View {
    times: Times,
    now: Timestamp,
}

pub(crate) fn run(extend: &Extend, output: Output) -> Result<(), Refusal> {
    let consent = match extend.dry_run {
        true => None,
        false => Some(Consent::of(extend.yes, output)?),
    };
    let home = Home::open()?;
    let config = Config::read(&home.config(), anyrig_providers::NAMES)?;
    let engine = Engine::open(home, config)?;
    let server = find::one(&engine, &extend.server)?;
    let Some(record) = &server.record else {
        return Err(not_known(&engine, &server.id)?);
    };
    let end = later(record, extend.time)?;
    let provider = engine.provider(&server.provider, &server.profile)?;
    let life = engine.life(&*provider);
    let plan = Extended::of(life.quote_extension(&server.id, end)?, None, &engine)?;
    let Some(consent) = consent else {
        output.answer(&plan)?;
        if !output.json {
            output.note("this was a dry run, so nothing was changed");
        }
        return Ok(());
    };
    if !output.json {
        output.print(&plan.text());
        consent.ask("Extend it?", "it keeps its old end")?;
    }
    engine::run(async {
        let id = server.id.clone();
        signals::watch(output, move || Some(stopped(&id)))?;
        let longer = life.extend(&server.id, end).await?;
        let proved = longer.record.server().and_then(|server| server.proved_end);
        output.answer(&Extended::of(longer, proved, &engine)?)
    })
}

/// The end this much later than the one it has proved.
fn later(record: &Record, time: SignedDuration) -> Result<Timestamp, Refusal> {
    let server = record.server();
    let end = server.map(|server| server.proved_end.unwrap_or(server.reserved_end));
    end.and_then(|end| end.checked_add(time).ok())
        .ok_or_else(|| Refusal::new(Cause::Usage, "That time is too long", "Give fewer hours"))
}

/// Why a server with no readable record cannot be extended: nobody can tell what it costs.
fn not_known(engine: &Engine, id: &RecordId) -> Result<Refusal, Refusal> {
    if engine.store.get(id)?.is_none()
        && let anyrig_base::proof::Found::Whole(proof) = Proof::read(&engine.home, id)?
    {
        return Ok(proof.not_recorded());
    }
    Ok(Refusal::new(
        Cause::RecordDamaged,
        format!("The record of server {id} cannot be read, so nobody can tell what it costs"),
        format!("End it instead: anyrig down {id}"),
    ))
}

fn stopped(id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::Stopped,
        format!("It was stopped at once, so server {id} holds its old end or the new one"),
        "Its money is set aside until the later of the two. The next start finds out which it is",
    )
}

impl Extended {
    /// `proved` is the end that the server holds now. Without it this is a plan.
    fn of(longer: Longer, proved: Option<Timestamp>, engine: &Engine) -> Result<Self, Refusal> {
        let record = longer.record;
        let server = record
            .server()
            .ok_or_else(|| Refusal::internal(format!("Record {} is no server", record.id)))?;
        Ok(Self {
            planned: proved.is_none(),
            old_end: longer.old_end,
            new_end: proved.unwrap_or(server.reserved_end),
            price_per_hour: server.price_per_hour,
            adds: longer.adds,
            most_it_can_cost: longer.most,
            caps: longer.rooms.into_iter().map(CapLeft::from).collect(),
            view: View {
                times: engine.times(),
                now: engine.now(),
            },
            id: record.id,
            name: record.name,
        })
    }
}

impl Answer for Extended {
    fn text(&self) -> String {
        let when = |end: Timestamp| {
            let left = span(end.duration_since(self.view.now));
            format!("{}, in {left}", self.view.times.whole(end))
        };
        if !self.planned {
            return format!(
                "\n{} proved its new end: {}.\n",
                clean(&self.name),
                when(self.new_end)
            );
        }
        let mut lines = vec![
            ("Server", format!("{}, {}", self.name, self.id)),
            ("Ends by itself", when(self.old_end)),
            ("New end", when(self.new_end)),
            ("Price", price(self.price_per_hour)),
            ("It adds", cost(self.adds)),
            ("Most it can cost", cost(self.most_it_can_cost)),
        ];
        lines.extend(caps(&self.caps));
        facts(&lines)
    }
}
