//! The rows of a report, each for some servers in some time.

use std::collections::BTreeMap;

use anyrig_caps::{Book, Cost, Money, sum};
use anyrig_store::money::Of;
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, words::plain};
use jiff::{Timestamp, ToSpan};

use super::{Ask, By, HoursSeen, ReportRow, UnitsUsed, idle::Sum};
use crate::{
    Desk, Month, Net,
    compare::{Whom, compare},
    month::start_of,
};

/// The servers that a report is about.
pub(crate) struct Picked<'a, 'b> {
    servers: Vec<&'a Money<'b>>,
    /// What a person said about servers whose records are damaged. The caps count it, so the total does too.
    stated: Vec<Cost>,
    /// The same for one that may belong to another project or account than the one that is asked about.
    unsure: Vec<Cost>,
    book: &'a Book<'b>,
    seen: &'a HoursSeen,
}

/// The row for what a person said. The records of these servers do not say what else they were.
const STATED: &str = "servers with a damaged record";

impl<'a, 'b> Picked<'a, 'b> {
    pub(crate) fn of(book: &'a Book<'b>, ask: &Ask, seen: &'a HoursSeen) -> Self {
        let is_meant = |one: &&Money<'_>| {
            let project = ask.project.as_deref();
            let account = ask.account.as_deref();
            project.is_none_or(|its| one.record.project.as_deref() == Some(its))
                && account.is_none_or(|its| one.account == Some(its))
        };
        let (mut stated, mut unsure) = (Vec::new(), Vec::new());
        for one in book.stated() {
            match (&ask.account, one.account) {
                (Some(account), Some(its)) if account != its => {}
                (Some(_), None) => unsure.push(one.cost),
                _ if ask.project.is_some() => unsure.push(one.cost),
                _ => stated.push(one.cost),
            }
        }
        Self {
            servers: book.servers.iter().filter(is_meant).collect(),
            stated,
            unsure,
            book,
            seen,
        }
    }

    pub(crate) fn servers(&self) -> &[&'a Money<'b>] {
        &self.servers
    }

    /// One row over all of them.
    pub(super) fn row(
        &self,
        name: String,
        server: Option<RecordId>,
        (from, to): (Timestamp, Timestamp),
        before: Option<Timestamp>,
        now: Timestamp,
    ) -> Result<ReportRow, Refusal> {
        let who = Who {
            servers: &self.servers,
            stated: &self.stated,
            // Nothing is missing in a time that is still to come.
            may_miss: from <= now && self.may_miss(from, to),
            seen: self.seen,
        };
        who.row(name, server, (from, to), before)
    }

    /// Whether a server may be missing that cost something in this time.
    fn may_miss(&self, from: Timestamp, to: Timestamp) -> bool {
        let costs = |one: &Cost| one.between(from, to) > Usd::ZERO;
        self.book.may_miss_a_server(from) || self.unsure.iter().any(costs)
    }

    /// A row for each day or month, also for one in which nothing ran, so that a gap is seen.
    pub(super) fn by_time(&self, desk: Desk<'_>, ask: &Ask) -> Result<Vec<ReportRow>, Refusal> {
        let is_day = ask.by == By::Day;
        let mut day = ask.from.to_zoned_datetime(desk.zone.clone()).date();
        if !is_day {
            day = day.first_of_month();
        }
        let mut rows = Vec::new();
        loop {
            let step = if is_day { 1.day() } else { 1.month() };
            let next = day
                .checked_add(step)
                .map_err(|e| Refusal::internal(format!("A day could not be counted: {e}")))?;
            let from = start_of(day, desk.zone)?;
            if from >= ask.to {
                return Ok(rows);
            }
            let to = start_of(next, desk.zone)?;
            let name = if is_day {
                day.to_string()
            } else {
                day.strftime("%Y-%m").to_string()
            };
            // The first and the last one may be cut, and the parts still add up to the whole.
            let from = from.max(ask.from);
            let mut row = self.row(name, None, (from, to.min(ask.to)), None, desk.now)?;
            // Nothing is missing in a day that is still to come.
            row.at_least &= from <= desk.now;
            rows.push(row);
            day = next;
        }
    }

    pub(super) fn by_name(&self, desk: Desk<'_>, ask: &Ask) -> Result<Vec<ReportRow>, Refusal> {
        let before = ask.before(desk.now);
        let mut groups: BTreeMap<(String, Option<RecordId>), Vec<&Money<'_>>> = BTreeMap::new();
        for one in &self.servers {
            let its = (ask.by == By::Server).then(|| one.record.id.clone());
            groups
                .entry((name(one, &ask.by), its))
                .or_default()
                .push(one);
        }
        let mut rows = Vec::new();
        for ((name, server), servers) in groups {
            let who = Who {
                servers: &servers,
                stated: &[],
                // The missing one may belong to any of these. A row for one server is about no other.
                may_miss: ask.by != By::Server && self.may_miss(ask.from, ask.to),
                seen: self.seen,
            };
            let mut row = who.row(name, server, (ask.from, ask.to), Some(before))?;
            if row.servers == 0 {
                continue;
            }
            if ask.by == By::Account {
                row.billed = self.billed(desk, ask, servers[0])?;
            }
            rows.push(row);
        }
        let times = (ask.from, ask.to);
        let who = Who {
            servers: &[],
            stated: &self.stated,
            may_miss: false,
            seen: self.seen,
        };
        let stated = who.row(STATED.to_owned(), None, times, Some(before))?;
        if stated.servers > 0 {
            rows.push(stated);
        }
        Ok(rows)
    }

    /// What the provider bills for the account of this server, when the report is about one whole month and that
    /// bill is kept. It asks nobody.
    fn billed(&self, desk: Desk<'_>, ask: &Ask, one: &Money<'_>) -> Result<Option<Net>, Refusal> {
        let month = Month::at(ask.from, desk.zone);
        if month.edges(desk.zone)? != (ask.from, ask.to) || ask.project.is_some() {
            return Ok(None);
        }
        let its = &one.record.account;
        let of = Of {
            provider: &its.provider,
            profile: &its.profile,
            account_id: &its.account_id,
        };
        let Some(bill) = desk.store.newest_bill(of, &month.to_string())? else {
            return Ok(None);
        };
        let whom = Whom {
            name: one.account.unwrap_or_default(),
            provider: &its.provider,
            profile: &its.profile,
            account_id: Some(&its.account_id),
            zone: &bill.zone,
        };
        Ok(compare(desk, whom, month, self.book, Some(&bill))?.billed)
    }
}

/// Those that one row is about.
struct Who<'a, 'b> {
    servers: &'a [&'a Money<'b>],
    stated: &'a [Cost],
    /// Whether a server may be missing here that cost something in this time.
    may_miss: bool,
    seen: &'a HoursSeen,
}

impl Who<'_, '_> {
    /// What these servers did in this time. A server counts when it ran or cost something in it.
    fn row(
        &self,
        name: String,
        server: Option<RecordId>,
        (from, to): (Timestamp, Timestamp),
        before: Option<Timestamp>,
    ) -> Result<ReportRow, Refusal> {
        let mut out = ReportRow {
            name,
            server,
            at_least: self.may_miss,
            before: before
                .map(|before| self.known_cost(before, from))
                .transpose()?
                .flatten(),
            ..ReportRow::default()
        };
        let mut costs = Vec::new();
        // The units of each kind, and whether some server's are missing in them.
        let mut units: BTreeMap<&str, (u64, bool)> = BTreeMap::new();
        let mut idle = Sum::default();
        if self.may_miss {
            idle.miss();
        }
        for one in self.servers {
            let unit = one.server.own_price.as_ref().map(|own| own.unit.as_str());
            let Some(cost) = one.cost else {
                if hides(one, from, to) {
                    // It ran all the same.
                    out.servers += 1;
                    out.at_least = true;
                    idle.miss();
                    if let Some(unit) = unit {
                        units.entry(unit).or_default().1 = true;
                    }
                }
                continue;
            };
            let (amount, seconds) = (cost.between(from, to), cost.seconds_between(from, to));
            if amount == Usd::ZERO && seconds == 0 {
                continue;
            }
            out.servers += 1;
            out.seconds += seconds;
            costs.push(amount);
            let seen = self.seen.get(&one.record.id).map_or(&[][..], Vec::as_slice);
            idle.add(one, cost, seen, (from, to));
            if let Some(unit) = unit {
                let sum = units.entry(unit).or_default();
                match one.units_since(from).zip(one.units_since(to)) {
                    Some((all, later)) => sum.0 = sum.0.saturating_add(all.saturating_sub(later)),
                    None => sum.1 = true,
                }
            }
        }
        let told = self.stated.iter().map(|one| one.between(from, to));
        let told = told.filter(|amount| *amount > Usd::ZERO);
        for amount in told {
            out.servers += 1;
            costs.push(amount);
            // Its record says no longer when it ran.
            idle.miss();
        }
        out.cost = sum(costs.into_iter())?;
        let units = units.into_iter().filter(|(_, sum)| *sum != (0, false));
        out.units = units
            .map(|(unit, (used, at_least))| UnitsUsed::of(unit, used, at_least))
            .collect();
        out.idle = idle.told()?;
        Ok(out)
    }

    /// What they cost in this time. Nothing when it cannot be told for one of them.
    fn known_cost(&self, from: Timestamp, to: Timestamp) -> Result<Option<Usd>, Refusal> {
        if self.servers.iter().any(|one| hides(one, from, to)) {
            return Ok(None);
        }
        let known = self.servers.iter().filter_map(|one| one.cost);
        let known = known.chain(self.stated.iter().copied());
        sum(known.map(|cost| cost.between(from, to))).map(Some)
    }
}

/// Whether it was there in this time and nobody can tell what it cost.
fn hides(one: &Money<'_>, from: Timestamp, to: Timestamp) -> bool {
    one.cost.is_none()
        && one.record.created_at < to
        && one.server.gone_at.is_none_or(|gone| gone >= from)
}

/// The row that a server stands in. Each one has exactly one value for each of these, so no server counts twice.
fn name(one: &Money<'_>, by: &By) -> String {
    let (record, server) = (one.record, one.server);
    let or =
        |text: Option<&String>, none: &str| text.map_or_else(|| none.to_owned(), |its| plain(its));
    match by {
        By::Project => or(record.project.as_ref(), "no project"),
        By::Account => one.account.map_or_else(
            || format!("{} {}", record.account.provider, record.account.profile),
            ToOwned::to_owned,
        ),
        By::Provider => record.account.provider.clone(),
        By::Type => server.server_type.clone(),
        By::Region => server.region.clone(),
        By::Asker => record.requester.to_string(),
        By::Server => plain(&record.name),
        By::Label(label) => or(record.labels.get(label), "no label"),
        // These have a row for each time and not for each name.
        By::Day | By::Month => String::new(),
    }
}
