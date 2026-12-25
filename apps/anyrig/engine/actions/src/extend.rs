//! A later end for a server that runs.

use anyrig_base::proof::{Found, Proof};
use anyrig_lifecycle::Longer;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    units,
    words::{clean, cost},
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    CapLeft, Engine,
    engine::View,
    find::Server,
    room::{Line, Say, caps},
};

/// A server with a later end.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Extended {
    /// True when it was only shown what would happen, and nothing was changed.
    pub planned: bool,
    pub id: RecordId,
    pub name: String,
    /// The end it had proved before.
    #[schemars(with = "String")]
    pub old_end: Timestamp,
    /// The end that it was read back to hold. In a plan, the end it would be asked for.
    #[schemars(with = "String")]
    pub new_end: Timestamp,
    pub price_per_hour: Usd,
    /// The price in words, with the units and their rate where the account pays in units.
    pub price: String,
    /// How much more is set aside for it.
    pub adds: Usd,
    /// What of that is for the saves that its jobs can send in that time. Nothing when none of them costs any.
    pub adds_for_saves: Option<Usd>,
    /// The most it can cost until the new end, all that it has cost already included.
    pub most_it_can_cost: Usd,
    /// What is left of each cap that covers it.
    pub caps: Vec<CapLeft>,
    #[serde(skip)]
    view: View,
}

/// The end this much later than the one that the server has proved.
pub fn later(engine: &Engine, server: &Server, time: SignedDuration) -> Result<Timestamp, Refusal> {
    let Some(record) = &server.record else {
        return Err(not_known(engine, &server.id)?);
    };
    let end = end_of(record);
    end.and_then(|end| end.checked_add(time).ok())
        .ok_or_else(|| Refusal::new(Cause::Usage, "That time is too long", "Give fewer hours"))
}

fn end_of(record: &Record) -> Option<Timestamp> {
    let server = record.server()?;
    Some(server.proved_end.unwrap_or(server.reserved_end))
}

/// Why a server with no readable record cannot be extended: nobody can tell what it costs.
fn not_known(engine: &Engine, id: &RecordId) -> Result<Refusal, Refusal> {
    if engine.store.get(id)?.is_none()
        && let Found::Whole(proof) = Proof::read(&engine.home, id)?
    {
        return Ok(proof.not_recorded());
    }
    Ok(Refusal::new(
        Cause::RecordDamaged,
        format!("The record of server {id} cannot be read, so nobody can tell what it costs"),
        format!("End it instead: anyrig down {id}"),
    ))
}

/// What is true of an extension that is cut off where it stands.
pub fn cut_off(id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::Stopped,
        format!("It was stopped at once, so server {id} holds its old end or the new one"),
        "Its money is set aside until the later of the two. The next start finds out which it is",
    )
}

impl Extended {
    pub fn planned(longer: Longer, engine: &Engine) -> Result<Self, Refusal> {
        Self::of(longer, None, engine)
    }

    pub fn done(longer: Longer, engine: &Engine) -> Result<Self, Refusal> {
        let proved = longer.record.server().and_then(|server| server.proved_end);
        Self::of(longer, proved, engine)
    }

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
            price: units::price(server.price_per_hour, server.own_price.as_deref()),
            adds: longer.adds,
            adds_for_saves: Some(longer.adds_saves).filter(|its| *its > Usd::ZERO),
            most_it_can_cost: longer.most,
            caps: longer.rooms.into_iter().map(CapLeft::from).collect(),
            view: engine.view(),
            id: record.id,
            name: record.name,
        })
    }

    /// Everything about a plan, for a person who has to agree to it.
    pub fn plan(&self) -> Vec<Line> {
        let mut lines = vec![("Server", format!("{}, {}", self.name, self.id))];
        lines.extend(self.numbers(CapLeft::text));
        lines
    }

    /// The same without the server, for a screen that shows it already.
    pub(crate) fn numbers(&self, say: Say) -> Vec<Line> {
        let saves = self.adds_for_saves;
        let saves =
            saves.map(|its| format!(", at most {} of it for traffic of its saves", cost(its)));
        let mut lines = vec![
            ("Ends by itself", self.view.when(self.old_end)),
            ("New end", self.view.when(self.new_end)),
            ("Price", self.price.clone()),
            (
                "It adds",
                format!("{}{}", cost(self.adds), saves.unwrap_or_default()),
            ),
            ("Most it can cost", cost(self.most_it_can_cost)),
        ];
        lines.extend(caps(&self.caps, say));
        lines
    }

    /// What came of it.
    pub fn says(&self) -> String {
        format!(
            "{} proved its new end: {}.",
            clean(&self.name),
            self.view.when(self.new_end)
        )
    }
}
