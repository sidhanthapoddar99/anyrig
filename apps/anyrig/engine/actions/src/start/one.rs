//! One server that a start gave, or would give.

use std::collections::BTreeMap;

use anyrig_caps::most_units;
use anyrig_types::{
    cause::Refusal,
    id::{NodeId, RecordId},
    money::Usd,
    record::{Body, Record},
    server::{Capacity, Group},
    units,
    words::{clean, cost, price},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use super::SpotFirst;
use crate::{
    CapLeft, Engine, Settled,
    beforehand::Beforehand,
    engine::View,
    find,
    room::{Line, Say, caps},
    strangers::NOTE,
};

/// A server that a start gave, or would give.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Rented {
    pub outcome: Outcome,
    /// anyrig's own ID of the server. A plan has none, unless the request key has a server already.
    pub id: Option<RecordId>,
    pub name: String,
    pub description: String,
    pub project: Option<String>,
    /// The project file that was in force.
    pub project_file: Option<String>,
    pub labels: BTreeMap<String, String>,
    /// The servers that were asked for with it. Nothing for one that was asked for alone.
    pub group: Option<Group>,
    pub provider: String,
    /// The account's name in the config.
    pub account: String,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    /// The most that an hour costs. Money is set aside for this one.
    pub price_per_hour: Usd,
    /// What an hour of a spot server costs right now, where that is less.
    pub now_per_hour: Option<Usd>,
    /// The price in words, with the units and their rate where the account pays in units.
    pub price: String,
    /// Whether something says beforehand that the provider takes a spot server back. Nothing for one on demand, and
    /// nothing in a plan where the provider can give such a warning.
    pub gives_notice: Option<bool>,
    /// With either capacity: the spot server that is tried first, or why it is not one.
    pub spot: Option<SpotFirst>,
    /// Whether ssh reaches it. Without that there is no shell on it, and everything else works as always.
    pub has_ssh: bool,
    /// When it ends by itself, as the server or its provider was read back to hold. Nothing for a plan.
    #[schemars(with = "Option<String>")]
    pub proved_end: Option<Timestamp>,
    /// The end that it was or would be asked for with. Money is set aside until then.
    #[schemars(with = "String")]
    pub reserved_end: Timestamp,
    /// The most it can cost until that end. Nothing when it cannot be told.
    pub most_it_can_cost: Option<Usd>,
    /// The most it can use until then of the unit that its account pays with, such as `14.4 compute units`.
    pub most_units: Option<String>,
    /// What is left of each cap that covers it, with its money set aside. Empty when nothing new starts.
    pub caps: Vec<CapLeft>,
    /// What the account's quotas and reservations say about a plan. Empty for a server that is there.
    pub beforehand: Beforehand,
    /// The other open servers with the same name, so that only an ID tells them apart.
    pub same_name: Vec<RecordId>,
    /// What earlier programs had left halfway. A plan settles nothing.
    pub settled: Vec<Settled>,
    /// The computer that asked for it.
    pub requester: NodeId,
    #[serde(skip)]
    pub(super) after_end_per_hour: Option<Usd>,
    /// Whether it only stands still when its provider takes it back.
    #[serde(skip)]
    pub(super) stands_still: bool,
    /// Whether its owner is a stranger. A person hears that before they agree.
    #[serde(skip)]
    pub(super) is_strangers: bool,
    #[serde(skip)]
    pub(super) view: View,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Nothing was started. With an ID, the request key has this server already, and asking for it gives it
    /// back when it still runs.
    Planned,
    /// It was started, it can be worked on, and it proved that it ends by itself.
    Started,
    /// The request key had this server already, and it still runs. Nothing was started.
    Reused,
}

/// What a person has to know before they start a server that no ssh reaches. Its end depends on a program on it, and
/// that is less than an end which the provider itself holds.
const LINKED: &str = "a small program on it ends it, and all that is on it is lost then, so pull what you need. If that \
                      program dies while this computer is off, only the provider ends it. There is no shell on it, and \
                      anyrig exec, push and pull work";

/// What a cap counts for a spot server. Its price can rise up to that of one on demand, and what it cost in truth is
/// known only from the bill.
const COUNTS: &str =
    "one on demand under your caps, also after it is gone, until its real cost is known";

/// The most that it can cost ends with the server, so what is not in there has to be said.
pub(super) fn after_end(hour: Usd, together: &str) -> Line {
    let what = format!(
        "{}{together} for what stays of it, until anyrig deletes that. A computer with anyrig has to be on",
        price(hour)
    );
    ("After its end", what)
}

impl Rented {
    pub(super) fn of(record: Record, account: String, engine: &Engine) -> Result<Self, Refusal> {
        let most_units = most_units(&record);
        let Body::Server(server) = record.body else {
            let what = format!("Record {} is no server", record.id);
            return Err(Refusal::internal(what));
        };
        let mut same_name = find::open_with_name(engine, &record.name)?;
        same_name.retain(|id| *id != record.id);
        let login = &record.account;
        let price = server.price();
        // It only adds a line to a plan, so it never keeps back what was just started.
        let is_strangers = engine.is_strangers(&login.provider, &login.profile);
        Ok(Self {
            outcome: Outcome::Planned,
            same_name,
            id: Some(record.id),
            name: record.name,
            description: record.description,
            project: record.project,
            project_file: engine.config.project.as_ref().map(|its| its.file.clone()),
            labels: record.labels,
            group: server.group,
            provider: record.account.provider,
            account,
            region: server.region,
            server_type: server.server_type,
            capacity: server.capacity,
            price_per_hour: server.price_per_hour,
            now_per_hour: server.taking.now_per_hour,
            price,
            gives_notice: server.taking.gives_notice,
            stands_still: server.taking.stands_still,
            spot: None,
            has_ssh: !server.is_linked,
            proved_end: server.proved_end,
            reserved_end: server.reserved_end,
            most_it_can_cost: None,
            most_units: most_units
                .zip(server.own_price.as_deref())
                .map(|(most, own)| format!("{} {}", units::number(most), own.unit)),
            caps: Vec::new(),
            beforehand: Beforehand::default(),
            settled: Vec::new(),
            requester: record.requester,
            after_end_per_hour: server.after_end_per_hour,
            is_strangers: is_strangers.unwrap_or_default(),
            view: engine.view(),
        })
    }

    /// Whether it says what a start would do, and nothing has a server yet.
    pub fn is_new_plan(&self) -> bool {
        self.outcome == Outcome::Planned && self.id.is_none()
    }

    /// Everything about a plan, for a person who has to agree to it.
    pub fn plan(&self) -> Vec<Line> {
        self.all(CapLeft::text)
    }

    pub(crate) fn all(&self, say: Say) -> Vec<Line> {
        let mut lines = vec![("Server", self.name.clone())];
        lines.extend(self.about());
        lines.extend(self.numbers(say));
        lines.extend(self.beforehand.lines());
        lines.extend(self.after_end_per_hour.map(|hour| after_end(hour, "")));
        lines.extend(self.good_to_know());
        if let Some(what) = self.same_name() {
            lines.push(("Same name", what));
        }
        lines
    }

    pub(super) fn good_to_know(&self) -> Option<Line> {
        (!self.has_ssh).then(|| ("Good to know", LINKED.to_owned()))
    }

    /// What it is, where it runs and who pays.
    pub(super) fn about(&self) -> Vec<Line> {
        let how = match self.capacity {
            Capacity::OnDemand => "on demand",
            Capacity::Spot => "spot",
        };
        let mut lines = Vec::new();
        if !self.description.is_empty() {
            lines.push(("What for", self.description.clone()));
        }
        lines.extend([
            ("Type", format!("{}, {how}", self.server_type)),
            ("Where", format!("{} at {}", self.region, self.provider)),
            ("Account", self.account.clone()),
        ]);
        lines.extend(self.taken_back());
        if self.is_strangers {
            lines.push(("Whose it is", NOTE.to_owned()));
        }
        lines.extend(self.project.iter().map(|name| ("Project", name.clone())));
        if !self.labels.is_empty() {
            let labels = self.labels.iter();
            let labels: Vec<_> = labels
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            lines.push(("Labels", labels.join(", ")));
        }
        lines.extend(
            self.project_file
                .iter()
                .map(|file| ("Project file", file.clone())),
        );
        lines
    }

    /// What a person has to know before they pay for a server that can go at any moment.
    fn taken_back(&self) -> Vec<Line> {
        let first = self.spot.iter().map(SpotFirst::says);
        let mut lines: Vec<_> = first.map(|says| ("Spot first", says)).collect();
        if self.capacity == Capacity::Spot {
            let warns = match self.gives_notice {
                Some(false) => ", and gives no warning before it",
                _ => ". It announces that shortly before",
            };
            let mut says = format!("the provider may take it back at any time{warns}");
            if self.stands_still {
                says += ". Then it only stands still and its disk bills on, until the background service of this \
                         computer ends it";
            }
            lines.push(("Can be taken", says));
            lines.push(("Counts as", COUNTS.to_owned()));
        }
        lines
    }

    /// What a start costs, when it ends and what is left then. They are the same lines for every start under
    /// the same caps, so a form can keep their places free.
    pub(crate) fn numbers(&self, say: Say) -> Vec<Line> {
        let most = match (self.most_it_can_cost.map(cost), &self.most_units) {
            (Some(most), Some(units)) => format!("{most}, or {units}"),
            (Some(most), None) => most,
            (None, _) => "not known".to_owned(),
        };
        let mut lines = vec![
            ("Price", self.price.clone()),
            ("Ends by itself", self.view.when(self.reserved_end)),
            ("Most it can cost", most),
        ];
        lines.extend(caps(&self.caps, say));
        lines
    }

    /// What to know when other open servers have its name.
    pub fn same_name(&self) -> Option<String> {
        if self.same_name.is_empty() {
            return None;
        }
        let ids: Vec<_> = self.same_name.iter().map(RecordId::as_str).collect();
        let has = if ids.len() == 1 {
            "an open server has this name already"
        } else {
            "open servers have this name already"
        };
        Some(format!(
            "{has}, so use IDs to tell them apart: {}",
            ids.join(", ")
        ))
    }

    fn its_id(&self) -> &str {
        self.id.as_ref().map(RecordId::as_str).unwrap_or_default()
    }

    /// What came of it, in one or two sentences.
    pub fn says(&self) -> String {
        let (id, name) = (self.its_id(), clean(&self.name));
        let end = self.view.when(self.proved_end.unwrap_or(self.reserved_end));
        match self.outcome {
            Outcome::Planned => format!(
                "This request key has a server already: {name}, {id}. It is given back when it still runs, and \
                 nothing new starts."
            ),
            Outcome::Started => {
                format!("{name} was started. It proved that it ends by itself: {end}.")
            }
            Outcome::Reused => format!(
                "{name} still runs, and nothing new was started. It proved that it ends by itself: {end}."
            ),
        }
    }

    /// How to go on with the server that it gave.
    pub fn next(&self) -> Vec<Line> {
        let id = self.its_id();
        vec![
            ("ID", id.to_owned()),
            if self.has_ssh {
                ("Open a shell on it", format!("anyrig ssh {id}"))
            } else {
                (
                    "Run a command on it",
                    format!("anyrig exec {id} -- <command>"),
                )
            },
            ("End it sooner", format!("anyrig down {id}")),
        ]
    }
}
