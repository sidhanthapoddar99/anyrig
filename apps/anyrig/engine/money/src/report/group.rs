//! The rows of a report, each for some servers and some kept things in some time.

use std::collections::BTreeMap;

use anyrig_caps::{Book, Cost, KeptMoney, Money, Stated, sum};
use anyrig_store::money::Of;
use anyrig_types::{
    cause::Refusal, id::RecordId, money::Usd, record::Record, server::Account, words::plain,
};
use jiff::{Timestamp, ToSpan};

use super::{
    Ask, By, Known, ReportRow, UnitsUsed,
    idle::Sum,
    waiting::{self, given},
};
use crate::{
    Desk, Month, Net,
    compare::{Whom, compare},
    month::start_of,
};

/// What a report is about.
pub(crate) struct Picked<'a, 'b> {
    servers: Vec<&'a Money<'b>>,
    /// The buckets, snapshots and images. They cost money beside the servers.
    kept: Vec<&'a KeptMoney<'b>>,
    /// What a person said about those whose records are damaged. The caps count it, so the total does too.
    stated: Vec<Stated<'b>>,
    /// The same for one that may belong to another project or account than the one that is asked about.
    unsure: Vec<Cost>,
    book: &'a Book<'b>,
    seen: Known<'a>,
}

/// The rows for what a person said. The records of these do not say what else they were.
const STATED: [(&str, bool); 2] = [
    ("servers with a damaged record", false),
    ("kept things with a damaged record", true),
];

impl<'a, 'b> Picked<'a, 'b> {
    /// `seen` is what somebody saw of the servers, and what each was started for.
    pub(crate) fn of(book: &'a Book<'b>, ask: &Ask, seen: Known<'a>) -> Self {
        let is_meant = |record: &Record, named: Option<&str>| {
            let project = ask.project.as_deref();
            let account = ask.account.as_deref();
            project.is_none_or(|its| record.project.as_deref() == Some(its))
                && account.is_none_or(|its| named == Some(its))
        };
        let (mut stated, mut unsure) = (Vec::new(), Vec::new());
        for one in book.stated() {
            match (&ask.account, one.account) {
                (Some(account), Some(its)) if account != its => {}
                (Some(_), None) => unsure.push(one.cost),
                _ if ask.project.is_some() => unsure.push(one.cost),
                _ => stated.push(one),
            }
        }
        Self {
            servers: book
                .servers
                .iter()
                .filter(|one| is_meant(one.record, one.account))
                .collect(),
            kept: book
                .kept
                .iter()
                .filter(|one| is_meant(one.record, one.account))
                .collect(),
            stated,
            unsure,
            book,
            seen,
        }
    }

    pub(crate) fn servers(&self) -> &[&'a Money<'b>] {
        &self.servers
    }

    pub(crate) fn kept(&self) -> &[&'a KeptMoney<'b>] {
        &self.kept
    }

    /// One row over all of them.
    pub(super) fn row(
        &self,
        name: String,
        (from, to): (Timestamp, Timestamp),
        before: Option<Timestamp>,
        now: Timestamp,
    ) -> Result<ReportRow, Refusal> {
        let who = Who {
            servers: &self.servers,
            kept: &self.kept,
            stated: &self.stated,
            // Nothing is missing in a time that is still to come.
            may_miss: (from <= now).then(|| self.may_miss(from, to)),
            seen: self.seen,
        };
        who.row(name, (from, to), before)
    }

    /// What may be missing that cost something in this time.
    fn may_miss(&self, from: Timestamp, to: Timestamp) -> Missing {
        let costs = |one: &Cost| one.between(from, to) > Usd::ZERO;
        Missing {
            // Nobody can tell any more which of the two an unsure one was.
            server: self.book.may_miss_a_server(from) || self.unsure.iter().any(costs),
            kept: self.book.may_miss_kept(from),
        }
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
            let mut row = self.row(name, (from, to.min(ask.to)), None, desk.now)?;
            // Nothing is missing in a day that is still to come.
            row.at_least &= from <= desk.now;
            rows.push(row);
            day = next;
        }
    }

    pub(super) fn by_name(&self, desk: Desk<'_>, ask: &Ask) -> Result<Vec<ReportRow>, Refusal> {
        let before = ask.before(desk.now);
        let mut groups: BTreeMap<(String, Option<RecordId>), Group<'_, '_>> = BTreeMap::new();
        let is_single = ask.by == By::Server;
        for one in &self.servers {
            let key = (
                name(&What::Server(one), &ask.by),
                is_single.then(|| one.record.id.clone()),
            );
            groups.entry(key).or_default().servers.push(one);
        }
        for one in &self.kept {
            let key = (
                name(&What::Kept(one), &ask.by),
                is_single.then(|| one.id().clone()),
            );
            groups.entry(key).or_default().kept.push(one);
        }
        let mut rows = Vec::new();
        let times = (ask.from, ask.to);
        for ((name, id), Group { servers, kept }) in groups {
            let who = Who {
                servers: &servers,
                kept: &kept,
                stated: &[],
                // The missing one may belong to any of these. A row for a single one is about no other.
                may_miss: (!is_single).then(|| self.may_miss(ask.from, ask.to)),
                seen: self.seen,
            };
            let mut row = who.row(name, times, Some(before))?;
            if row.servers + row.kept == 0 {
                continue;
            }
            if servers.is_empty() {
                row.kept_id = id;
            } else {
                row.server = id;
            }
            if ask.by == By::Account {
                let server = servers.first().map(|one| (one.record, one.account));
                let its = server.or_else(|| kept.first().map(|one| (one.record, one.account)));
                if let Some((record, named)) = its {
                    row.billed = self.billed(desk, ask, &record.account, named)?;
                }
            }
            rows.push(row);
        }
        for (name, is_kept) in STATED {
            let stated = self.stated.iter().filter(|one| one.is_kept == is_kept);
            let who = Who {
                servers: &[],
                kept: &[],
                stated: &stated.copied().collect::<Vec<_>>(),
                may_miss: None,
                seen: self.seen,
            };
            let row = who.row(name.to_owned(), times, Some(before))?;
            if row.servers + row.kept > 0 {
                rows.push(row);
            }
        }
        Ok(rows)
    }

    /// What the provider bills for this account, when the report is about one whole month and that bill is kept. It
    /// asks nobody.
    fn billed(
        &self,
        desk: Desk<'_>,
        ask: &Ask,
        its: &Account,
        named: Option<&str>,
    ) -> Result<Option<Net>, Refusal> {
        let month = Month::at(ask.from, desk.zone);
        if month.edges(desk.zone)? != (ask.from, ask.to) || ask.project.is_some() {
            return Ok(None);
        }
        let of = Of {
            provider: &its.provider,
            profile: &its.profile,
            account_id: &its.account_id,
        };
        let Some(bill) = desk.store.newest_bill(of, &month.to_string())? else {
            return Ok(None);
        };
        let whom = Whom {
            name: named.unwrap_or_default(),
            provider: &its.provider,
            profile: &its.profile,
            account_id: Some(&its.account_id),
            zone: &bill.zone,
        };
        Ok(compare(desk, whom, month, self.book, Some(&bill))?.billed)
    }
}

/// What stands in one row together.
#[derive(Default)]
struct Group<'a, 'b> {
    servers: Vec<&'a Money<'b>>,
    kept: Vec<&'a KeptMoney<'b>>,
}

/// What may be missing in a row although it cost something in its time.
#[derive(Clone, Copy)]
struct Missing {
    server: bool,
    kept: bool,
}

/// Those that one row is about.
struct Who<'a, 'b> {
    servers: &'a [&'a Money<'b>],
    kept: &'a [&'a KeptMoney<'b>],
    stated: &'a [Stated<'b>],
    /// Nothing when nothing can be missing here.
    may_miss: Option<Missing>,
    seen: Known<'a>,
}

impl Who<'_, '_> {
    /// What these did in this time. A server counts when it ran or cost something in it, and a kept thing when it was
    /// there.
    fn row(
        &self,
        name: String,
        (from, to): (Timestamp, Timestamp),
        before: Option<Timestamp>,
    ) -> Result<ReportRow, Refusal> {
        let mut out = ReportRow {
            name,
            at_least: self.may_miss.is_some_and(|its| its.server || its.kept),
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
        let mut waited = waiting::Sum::default();
        // Only a server can be idle.
        if self.may_miss.is_some_and(|its| its.server) {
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
            let given = given(one, self.seen.starters);
            waited.add(one, cost, given, (from, to));
            // While it waited in a pool it was not idle.
            if let Some(from) = given.map(|given| given.max(from)).filter(|from| *from < to) {
                let seen = self
                    .seen
                    .hours
                    .get(&one.record.id)
                    .map_or(&[][..], Vec::as_slice);
                idle.add(one, cost, seen, (from, to));
            }
            if let Some(unit) = unit {
                let sum = units.entry(unit).or_default();
                match one.units_since(from).zip(one.units_since(to)) {
                    Some((all, later)) => sum.0 = sum.0.saturating_add(all.saturating_sub(later)),
                    None => sum.1 = true,
                }
            }
        }
        let mut kept = Vec::new();
        for one in self.kept.iter().filter(|one| one.was_there(from, to)) {
            out.kept += 1;
            kept.push(one.between(from, to)?);
        }
        for one in self.stated {
            let amount = one.cost.between(from, to);
            if amount == Usd::ZERO {
                continue;
            }
            if one.is_kept {
                out.kept += 1;
                kept.push(amount);
            } else {
                out.servers += 1;
                costs.push(amount);
                // Its record says no longer when it ran.
                idle.miss();
            }
        }
        out.kept_cost = sum(kept.into_iter())?;
        out.cost = sum(costs.into_iter().chain([out.kept_cost]))?;
        let units = units.into_iter().filter(|(_, sum)| *sum != (0, false));
        out.units = units
            .map(|(unit, (used, at_least))| UnitsUsed::of(unit, used, at_least))
            .collect();
        out.idle = idle.told()?;
        out.waiting = waited.told()?;
        Ok(out)
    }

    /// What they cost in this time. Nothing when it cannot be told for one of them.
    fn known_cost(&self, from: Timestamp, to: Timestamp) -> Result<Option<Usd>, Refusal> {
        if self.servers.iter().any(|one| hides(one, from, to)) {
            return Ok(None);
        }
        let known = self.servers.iter().filter_map(|one| one.cost);
        let known = known.chain(self.stated.iter().map(|one| one.cost));
        let kept = self.kept.iter().map(|one| one.between(from, to));
        let kept = kept.collect::<Result<Vec<_>, _>>()?;
        sum(known.map(|cost| cost.between(from, to)).chain(kept)).map(Some)
    }
}

/// Whether it was there in this time and nobody can tell what it cost.
fn hides(one: &Money<'_>, from: Timestamp, to: Timestamp) -> bool {
    one.cost.is_none()
        && one.record.created_at < to
        && one.server.gone_at.is_none_or(|gone| gone >= from)
}

enum What<'a, 'b> {
    Server(&'a Money<'b>),
    Kept(&'a KeptMoney<'b>),
}

/// The row that it stands in. Each one has exactly one value for each of these, so nothing counts twice.
fn name(one: &What<'_, '_>, by: &By) -> String {
    let (record, account) = match one {
        What::Server(one) => (one.record, one.account),
        What::Kept(one) => (one.record, one.account),
    };
    let or =
        |text: Option<&String>, none: &str| text.map_or_else(|| none.to_owned(), |its| plain(its));
    match by {
        By::Project => or(record.project.as_ref(), "no project"),
        By::Account => account.map_or_else(
            || format!("{} {}", record.account.provider, record.account.profile),
            ToOwned::to_owned,
        ),
        By::Provider => record.account.provider.clone(),
        By::Type => match one {
            What::Server(one) => one.server.server_type.clone(),
            What::Kept(one) => one.kept.what.word().to_owned(),
        },
        By::Region => match one {
            What::Server(one) => one.server.region.clone(),
            What::Kept(one) => one.kept.region.clone(),
        },
        By::Asker => record.requester.to_string(),
        By::Server => match one {
            What::Server(_) => plain(&record.name),
            // It stands among the servers here, so its row says what it is.
            What::Kept(one) => format!("{} {}", one.kept.what.word(), plain(&record.name)),
        },
        By::Label(label) => or(record.labels.get(label), "no label"),
        // These have a row for each time and not for each name.
        By::Day | By::Month => String::new(),
    }
}
