//! The servers of a group that a start gave, or would give.

use anyrig_caps::sum;
use anyrig_lifecycle::{NotStarted, Size};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    server::Group,
    words::{clean, cost, count, price},
};
use schemars::JsonSchema;
use serde::Serialize;

use super::{
    Outcome, Rented, SpotFirst,
    one::{after_end, why_there},
};
use crate::{
    CapLeft, Settled,
    beforehand::Beforehand,
    choose::Chosen,
    room::{Line, Say, caps},
};

/// Several servers that one request started together, or would start.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct RentedGroup {
    pub outcome: Outcome,
    /// The ID of its first server, which every server of the group names. A plan has none, unless the request
    /// key has a group already.
    pub id: Option<RecordId>,
    /// The group's name. Its servers have this name and their number.
    pub name: String,
    /// How many were asked for, and how many at least had to come up.
    pub asked: u32,
    pub at_least: u32,
    /// Those that are ready for use, or that would start. Each one has its own ID, end and record. What is left
    /// of the caps and what was settled stands only beside them, because it is about all of them.
    pub servers: Vec<Rented>,
    /// Those that there was room for and that did not come up. They are gone, unless their refusal says
    /// otherwise.
    pub missing: Vec<Missing>,
    /// Why there was no room for all that were asked for.
    pub why_not_all: Option<Refusal>,
    /// The most that all of `servers` together cost in an hour.
    pub price_per_hour: Usd,
    /// What spot servers cost together in an hour right now, where that is less.
    pub now_per_hour: Option<Usd>,
    /// With either capacity: the spot servers that are tried first, or why there are none.
    pub spot: Option<SpotFirst>,
    /// What stays of all of them bills this much in an hour after their end.
    #[serde(skip)]
    pub(super) after_end_per_hour: Option<Usd>,
    /// The most that they can cost together until their end. Nothing when it cannot be told.
    pub most_they_can_cost: Option<Usd>,
    /// What is left of each cap that covers them, with their money set aside. Empty when nothing new starts.
    pub caps: Vec<CapLeft>,
    /// What the account's quotas and reservations say about a plan. Empty for servers that are there.
    pub beforehand: Beforehand,
    /// What earlier programs had left halfway. A plan settles nothing.
    pub settled: Vec<Settled>,
    /// Why they run there, when anyrig chose the place. Nothing when a person named everything.
    pub chosen: Option<Chosen>,
}

/// A server of the group that did not come up.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Missing {
    pub id: RecordId,
    pub name: String,
    pub why: Refusal,
}

impl From<NotStarted> for Missing {
    fn from(one: NotStarted) -> Self {
        Self {
            id: one.id,
            name: one.name,
            why: one.why,
        }
    }
}

impl RentedGroup {
    pub(super) fn of(servers: Vec<Rented>, size: Size, outcome: Outcome) -> Result<Self, Refusal> {
        let (id, name) = servers
            .first()
            .and_then(|one| one.group.as_ref())
            .map(|group| (Some(group.id.clone()), group.name.clone()))
            .ok_or_else(|| Refusal::internal("A group has no server"))?;
        let price = sum(servers.iter().map(|one| one.price_per_hour))?;
        let now = servers.iter().map(|one| one.now_per_hour);
        let now = now.collect::<Option<Vec<_>>>();
        // They are of one kind, so either all of them say it or none.
        let after = servers.iter().map(|one| one.after_end_per_hour);
        let after = after.collect::<Option<Vec<_>>>();
        Ok(Self {
            outcome,
            id,
            name,
            asked: size.count,
            at_least: size.at_least,
            servers,
            missing: Vec::new(),
            why_not_all: None,
            price_per_hour: price,
            now_per_hour: now.map(|all| sum(all.into_iter())).transpose()?,
            spot: None,
            after_end_per_hour: after.map(|all| sum(all.into_iter())).transpose()?,
            most_they_can_cost: None,
            caps: Vec::new(),
            beforehand: Beforehand::default(),
            settled: Vec::new(),
            chosen: None,
        })
    }

    pub(super) fn all(&self, say: Say) -> Vec<Line> {
        let mut lines = why_there(self.chosen.as_ref());
        lines.push(("Servers", self.names()));
        lines.extend(self.servers.first().into_iter().flat_map(Rented::about));
        lines.extend(self.numbers(say));
        lines.extend(self.beforehand.lines());
        let after = self.after_end_per_hour;
        lines.extend(after.map(|hour| after_end(hour, &self.together())));
        lines.extend(self.servers.first().and_then(Rented::good_to_know));
        if let Some(note) = self.note() {
            lines.push(("To know", note));
        }
        lines
    }

    /// Whom a number is about.
    fn together(&self) -> String {
        match self.servers.len() {
            1 => String::new(),
            2 => " for both".to_owned(),
            all => format!(" for all {all}"),
        }
    }

    pub(super) fn numbers(&self, say: Say) -> Vec<Line> {
        let together = self.together();
        // They are asked for at one moment, so one end holds for all.
        let its = self.servers.first();
        let end = its.map_or_else(String::new, |one| one.view.when(one.reserved_end));
        let most = self.most_they_can_cost;
        let most = most.map(|most| format!("{}{together}", cost(most)));
        let mut lines = vec![
            ("Price", self.price(&together)),
            ("Ends by itself", end),
            (
                "Most it can cost",
                most.unwrap_or_else(|| "not known".to_owned()),
            ),
        ];
        // Each of them has the same, and the most above is for all.
        let each = self.servers.first().map(Rented::parts).unwrap_or_default();
        let is_one = self.servers.len() == 1;
        lines.extend(each.into_iter().map(|(name, what)| {
            let what = if is_one { what } else { format!("each {what}") };
            (name, what)
        }));
        lines.extend(caps(&self.caps, say));
        lines
    }

    fn price(&self, together: &str) -> String {
        let most = price(self.price_per_hour);
        match self.now_per_hour {
            Some(now) => format!("{}{together} now, and never more than {most}", price(now)),
            None => format!("{most}{together}"),
        }
    }

    /// Such as "demo-1 to demo-3".
    fn names(&self) -> String {
        let name = |one: &Rented| clean(&one.name);
        match self.servers.as_slice() {
            [] => String::new(),
            [one] => name(one),
            [one, other] => format!("{} and {}", name(one), name(other)),
            [first, .., last] => {
                let is_whole = self.missing.is_empty();
                let some = format!("{} to {}", name(first), name(last));
                if is_whole {
                    return format!("{some}, {} of them", self.servers.len());
                }
                let all: Vec<_> = self.servers.iter().map(name).collect();
                all.join(", ")
            }
        }
    }

    pub(super) fn note(&self) -> Option<String> {
        let mut says = Vec::new();
        if let Some(why) = &self.why_not_all {
            says.push(format!(
                "There is room for {} of {}. With one more: {}",
                self.servers.len() + self.missing.len(),
                self.asked,
                why.message
            ));
        }
        let same = self.servers.iter().find_map(Rented::same_name);
        says.extend(same.map(|what| format!("Same name: {what}")));
        (!says.is_empty()).then(|| says.join(". "))
    }

    pub(super) fn says(&self) -> String {
        let (some, all) = (self.servers.len(), self.asked as usize);
        let servers = if some == all {
            count(all, "server")
        } else {
            format!("{some} of {}", count(all, "server"))
        };
        let is_one = some == 1;
        let (were, run) = if is_one {
            ("was", "runs")
        } else {
            ("were", "run")
        };
        let end = self.servers.iter().filter_map(|one| {
            let end = one.proved_end?;
            Some((end, one.view.when(end)))
        });
        let end = end.min_by_key(|(end, _)| *end);
        let end = end.map_or_else(String::new, |(_, when)| format!(": {when}"));
        let proved = if is_one {
            format!("It proved that it ends by itself{end}.")
        } else {
            format!("Each of them proved that it ends by itself{end}.")
        };
        let names = self.names();
        let mut says = match self.outcome {
            Outcome::Planned => format!(
                "This request key has {servers} already: {names}. They are given back when they still run, and \
                 nothing new starts."
            ),
            Outcome::Started => format!("{servers} {were} started: {names}. {proved}"),
            Outcome::Taken => format!("{servers} waited in a pool: {names}. {proved}"),
            Outcome::Reused => {
                format!("{servers} still {run}, and nothing new was started: {names}. {proved}")
            }
        };
        if self.outcome == Outcome::Started
            && let Some(why) = &self.why_not_all
        {
            says += &format!(" There was no room for one more: {}.", why.message);
        }
        for one in &self.missing {
            says += &format!(
                " {} did not come up: {}.",
                clean(&one.name),
                one.why.message
            );
        }
        says
    }

    /// The label that ends all of them, as a word for a shell.
    fn label(&self) -> String {
        let its = self.servers.first();
        let its = its.and_then(|one| one.labels.get(Group::LABEL));
        let label = format!("{}={}", Group::LABEL, its.unwrap_or(&self.name));
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "=._-/:@".contains(c);
        if label.chars().all(is_plain) {
            label
        } else {
            format!("'{}'", label.replace('\'', "'\\''"))
        }
    }

    pub(super) fn next(&self) -> Vec<Line> {
        let label = self.label();
        vec![
            ("Their label", label.clone()),
            (
                "End them sooner",
                format!("anyrig down --label {label} --many"),
            ),
        ]
    }
}
