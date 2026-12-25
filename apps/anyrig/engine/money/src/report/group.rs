//! The rows of a report, each for some servers in some time.

use std::collections::BTreeMap;

use anyrig_caps::{Book, Money, sum};
use anyrig_store::money::Of;
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, words::plain};
use jiff::{Timestamp, ToSpan};

use super::{Ask, By, ReportRow, UnitsUsed};
use crate::{
    Desk, Month, Net,
    compare::{Whom, compare},
    month::start_of,
};

/// The servers that a report is about.
pub(crate) struct Picked<'a, 'b> {
    servers: Vec<&'a Money<'b>>,
    book: &'a Book<'b>,
}

impl<'a, 'b> Picked<'a, 'b> {
    pub(crate) fn of(book: &'a Book<'b>, ask: &Ask) -> Self {
        let is_meant = |one: &&Money<'_>| {
            let project = ask.project.as_deref();
            let account = ask.account.as_deref();
            project.is_none_or(|its| one.record.project.as_deref() == Some(its))
                && account.is_none_or(|its| one.account == Some(its))
        };
        Self {
            servers: book.servers.iter().filter(is_meant).collect(),
            book,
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
    ) -> Result<ReportRow, Refusal> {
        row(&self.servers, name, server, (from, to), before)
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
            rows.push(self.row(name, None, (from.max(ask.from), to.min(ask.to)), None)?);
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
            let mut row = row(&servers, name, server, (ask.from, ask.to), Some(before))?;
            if row.servers == 0 {
                continue;
            }
            if ask.by == By::Account {
                row.billed = self.billed(desk, ask, servers[0])?;
            }
            rows.push(row);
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

/// What these servers did in this time. A server counts when it ran or cost something in it.
pub(super) fn row(
    servers: &[&Money<'_>],
    name: String,
    server: Option<RecordId>,
    (from, to): (Timestamp, Timestamp),
    before: Option<Timestamp>,
) -> Result<ReportRow, Refusal> {
    let was_there = |one: &Money<'_>, from: Timestamp, to: Timestamp| {
        one.record.created_at < to && one.server.gone_at.is_none_or(|gone| gone >= from)
    };
    let mut out = ReportRow {
        name,
        server,
        ..ReportRow::default()
    };
    let hides = |one: &Money<'_>, from, to| one.cost.is_none() && was_there(one, from, to);
    if let Some(before) = before
        && !servers.iter().any(|one| hides(one, before, from))
    {
        let known = servers.iter().filter_map(|one| one.cost);
        out.before = Some(sum(known.map(|cost| cost.between(before, from)))?);
    }
    let mut costs = Vec::new();
    let mut units: BTreeMap<&str, u64> = BTreeMap::new();
    for one in servers {
        let Some(cost) = one.cost else {
            // It ran all the same.
            let is_in = hides(one, from, to);
            out.servers += usize::from(is_in);
            out.at_least |= is_in;
            continue;
        };
        let (amount, seconds) = (cost.between(from, to), cost.seconds_between(from, to));
        if amount == Usd::ZERO && seconds == 0 {
            continue;
        }
        out.servers += 1;
        out.seconds += seconds;
        costs.push(amount);
        if let Some(own) = &one.server.own_price
            && let Some(used) = one.units_since(from).zip(one.units_since(to))
        {
            let sum = units.entry(own.unit.as_str()).or_default();
            *sum = sum.saturating_add(used.0.saturating_sub(used.1));
        }
    }
    out.cost = sum(costs.into_iter())?;
    let units = units.into_iter().filter(|(_, used)| *used > 0);
    out.units = units
        .map(|(unit, used)| UnitsUsed::of(unit, used))
        .collect();
    Ok(out)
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
