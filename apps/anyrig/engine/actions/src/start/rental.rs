//! What a start gives or would give, for one server and for several.

use anyrig_lifecycle::{GroupQuote, Size, StartedGroup};
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, record::Record, words::clean};
use schemars::JsonSchema;
use serde::Serialize;

use super::{Missing, Outcome, Rented, RentedGroup, SpotFirst};
use crate::{
    CapLeft, Engine, Settled,
    beforehand::Beforehand,
    choose::Chosen,
    room::{Line, Say},
};

/// One server, or the servers of a group. A program that asked for a number of servers always gets a group,
/// also when the number was one.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Rental {
    One(Box<Rented>),
    Several(Box<RentedGroup>),
}

/// What is left of the caps, and of what earlier programs had left.
struct Around {
    outcome: Outcome,
    missing: Vec<Missing>,
    why_not_all: Option<Refusal>,
    caps: Vec<CapLeft>,
    settled: Vec<Settled>,
}

impl Rental {
    /// What the start of this quote would do, and what the account says about it.
    pub fn planned(
        quote: GroupQuote,
        beforehand: Beforehand,
        size: Option<Size>,
        account: &str,
        engine: &Engine,
    ) -> Result<Self, Refusal> {
        let is_new = !quote.is_reused;
        let around = Around {
            outcome: Outcome::Planned,
            missing: Vec::new(),
            why_not_all: quote.why_not_all,
            caps: quote.rooms.into_iter().map(CapLeft::from).collect(),
            settled: Vec::new(),
        };
        let mut all = Self::of(quote.servers, size, account, around, engine)?;
        all.each(|one| {
            // What a start would write down has no ID yet, and what runs has shown its end to nobody here.
            one.id = one.id.take().filter(|_| !is_new);
            one.proved_end = None;
        });
        match &mut all {
            Self::One(one) => one.beforehand = beforehand,
            Self::Several(all) => all.beforehand = beforehand,
        }
        Ok(all.costs(quote.most))
    }

    pub fn done(
        started: StartedGroup,
        size: Option<Size>,
        account: &str,
        settled: Vec<Settled>,
        engine: &Engine,
    ) -> Result<Self, Refusal> {
        let around = Around {
            outcome: if started.is_reused {
                Outcome::Reused
            } else {
                Outcome::Started
            },
            missing: started.failed.into_iter().map(Missing::from).collect(),
            why_not_all: started.why_not_all,
            caps: started.rooms.into_iter().map(CapLeft::from).collect(),
            settled,
        };
        Ok(Self::of(started.servers, size, account, around, engine)?.costs(started.most))
    }

    fn of(
        records: Vec<Record>,
        size: Option<Size>,
        account: &str,
        around: Around,
        engine: &Engine,
    ) -> Result<Self, Refusal> {
        let one = |record| Rented::of(record, account.to_owned(), engine);
        let mut servers: Vec<_> = records.into_iter().map(one).collect::<Result<_, _>>()?;
        for one in &mut servers {
            one.outcome = around.outcome;
        }
        let Around {
            outcome,
            missing,
            why_not_all,
            caps,
            settled,
        } = around;
        if let Some(size) = size {
            let group = RentedGroup::of(servers, size, outcome)?;
            return Ok(Self::Several(Box::new(RentedGroup {
                missing,
                why_not_all,
                caps,
                settled,
                ..group
            })));
        }
        let one = servers
            .pop()
            .ok_or_else(|| Refusal::internal("A start gave no server"))?;
        Ok(Self::One(Box::new(Rented {
            caps,
            settled,
            ..one
        })))
    }

    fn each(&mut self, change: impl Fn(&mut Rented)) {
        match self {
            Self::One(one) => change(one),
            Self::Several(all) => {
                all.servers.iter_mut().for_each(change);
                all.id = all.servers.first().and_then(|one| one.id.clone());
            }
        }
    }

    fn costs(mut self, most: Option<Usd>) -> Self {
        match &mut self {
            Self::One(one) => one.most_it_can_cost = most,
            Self::Several(all) => all.most_they_can_cost = most,
        }
        self
    }

    /// With either capacity: what becomes of the wish for a spot server.
    #[must_use]
    pub(super) fn tries_spot(mut self, first: Option<SpotFirst>) -> Self {
        match &mut self {
            Self::One(one) => one.spot = first,
            Self::Several(all) => {
                // It is about all of them, and the lines about what they are come from the first.
                if let Some(one) = all.servers.first_mut() {
                    one.spot.clone_from(&first);
                }
                all.spot = first;
            }
        }
        self
    }

    /// The same once it has started, with why it is no spot server.
    #[must_use]
    pub fn fell_back(self, why: Option<Refusal>) -> Self {
        self.tries_spot(why.map(|why| SpotFirst {
            now_per_hour: None,
            why_not: Some(why),
        }))
    }

    /// The same with the reason for its place, when anyrig chose it.
    #[must_use]
    pub fn because(mut self, chosen: Option<&Chosen>) -> Self {
        let its = match &mut self {
            Self::One(one) => &mut one.chosen,
            Self::Several(all) => &mut all.chosen,
        };
        *its = chosen.cloned();
        self
    }

    /// The reason for its place in one sentence, when anyrig chose it.
    pub fn why(&self) -> Option<&str> {
        let chosen = match self {
            Self::One(one) => &one.chosen,
            Self::Several(all) => &all.chosen,
        };
        chosen.as_ref().map(|its| its.reason.as_str())
    }

    pub const fn outcome(&self) -> Outcome {
        match self {
            Self::One(one) => one.outcome,
            Self::Several(all) => all.outcome,
        }
    }

    /// Whether it says what a start would do, and nothing has a server yet.
    pub fn is_new_plan(&self) -> bool {
        self.outcome() == Outcome::Planned && self.servers().is_empty()
    }

    /// The servers that there are, first to last.
    pub fn servers(&self) -> Vec<RecordId> {
        match self {
            Self::One(one) => one.id.clone().into_iter().collect(),
            Self::Several(all) => all
                .servers
                .iter()
                .filter_map(|one| one.id.clone())
                .collect(),
        }
    }

    /// The one server, or the first of them.
    pub fn first(&self) -> Option<&Rented> {
        match self {
            Self::One(one) => Some(one),
            Self::Several(all) => all.servers.first(),
        }
    }

    /// The most that all of it can cost until its end. Nothing when it cannot be told.
    pub const fn most(&self) -> Option<Usd> {
        match self {
            Self::One(one) => one.most_it_can_cost,
            Self::Several(all) => all.most_they_can_cost,
        }
    }

    /// One server by its name, and a group by its own.
    pub fn name(&self) -> &str {
        match self {
            Self::One(one) => &one.name,
            Self::Several(all) => &all.name,
        }
    }

    /// Everything about a plan, for a person who has to agree to it.
    pub fn plan(&self) -> Vec<Line> {
        self.all(CapLeft::text)
    }

    pub(crate) fn all(&self, say: Say) -> Vec<Line> {
        match self {
            Self::One(one) => one.all(say),
            Self::Several(all) => all.all(say),
        }
    }

    /// The price, the end, the most it can cost and what is left then. They are the same lines for every start
    /// under the same caps, so a form can keep their places free.
    pub(crate) fn numbers(&self, say: Say) -> Vec<Line> {
        match self {
            Self::One(one) => one.numbers(say),
            Self::Several(all) => all.numbers(say),
        }
    }

    /// The question to a person, whether all that a plan has room for should start.
    pub(crate) fn asks(&self) -> String {
        match self {
            Self::Several(all) if all.servers.len() > 1 => {
                format!("Start {} servers?", all.servers.len())
            }
            _ => "Start this server?".to_owned(),
        }
    }

    /// What to know when other open servers have the name, or when there is no room for all.
    pub fn note(&self) -> Option<String> {
        match self {
            Self::One(one) => {
                let same = one.same_name();
                same.map(|what| format!("Same name: {what}"))
            }
            Self::Several(all) => all.note(),
        }
    }

    /// What came of it, in a few sentences.
    pub fn says(&self) -> String {
        let says = match self {
            Self::One(one) => one.says(),
            Self::Several(all) => all.says(),
        };
        match self.why_on_demand() {
            Some(why) if self.outcome() == Outcome::Started => format!("{says} {why}."),
            _ => says,
        }
    }

    /// Why it is no spot server although one would have done. Nobody gets the dearer one without being told.
    pub fn why_on_demand(&self) -> Option<String> {
        let spot = match self {
            Self::One(one) => &one.spot,
            Self::Several(all) => &all.spot,
        };
        let why = spot.as_ref()?.why_not.as_ref()?;
        let why = clean(why.message.trim_end_matches('.'));
        Some(format!(
            "It is on demand, because no spot server was to be had: {why}"
        ))
    }

    /// How to go on with what it gave.
    pub fn next(&self) -> Vec<Line> {
        match self {
            Self::One(one) => one.next(),
            Self::Several(all) => all.next(),
        }
    }
}
