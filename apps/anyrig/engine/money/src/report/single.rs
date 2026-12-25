//! The single rows behind a report, for a file that another program reads.

use anyrig_caps::{Book, KeptMoney};
use anyrig_store::Records;
use anyrig_types::{
    cause::Refusal,
    money::Usd,
    record::{Body, Record},
    words::plain,
};
use jiff::Timestamp;

use super::{
    Ask, By, Known, ReportRow, Waiting,
    group::Picked,
    idle::Sum,
    waiting::{Sum as Waited, given},
};
use crate::{Desk, Idle};

/// A cell of a file. A number is written as it is. A text may come from anybody and is made harmless.
pub(crate) enum Cell {
    Text(String),
    Number(String),
    Is(bool),
}

pub(crate) struct Lines {
    pub(crate) head: Vec<&'static str>,
    pub(crate) rows: Vec<Vec<Cell>>,
}

pub(crate) fn text(text: impl Into<String>) -> Cell {
    Cell::Text(text.into())
}

/// Money as a number with six decimals. The currency stands in a column of its own.
pub(crate) fn money(micros: u64) -> Cell {
    Cell::Number(format!("{}.{:06}", micros / 1_000_000, micros % 1_000_000))
}

/// What a row cost, and whether that is only the least it can be. Empty and never 0 when nobody can tell any of it.
pub(crate) fn cost(row: &ReportRow) -> [Cell; 2] {
    let is_known = !row.at_least || row.cost > Usd::ZERO;
    let amount = if is_known {
        money(row.cost.micros())
    } else {
        text("")
    };
    [amount, Cell::Is(row.at_least)]
}

/// The names of what [`idle`] gives.
pub(crate) const IDLE: [&str; 4] = [
    "idle_seconds",
    "idle_is_at_least",
    "idle_cost_usd",
    "idle_units",
];

/// How long it did nothing, and what that cost. Empty and never 0 when nobody can tell any of it.
pub(crate) fn idle(idle: Option<&Idle>) -> [Cell; 4] {
    let Some(its) = idle else {
        return [text(""), Cell::Is(true), text(""), text("")];
    };
    let units: Vec<_> = its.units.iter().map(|one| one.text.as_str()).collect();
    [
        Cell::Number(its.seconds.to_string()),
        Cell::Is(its.at_least),
        its.cost
            .map_or_else(|| text(""), |cost| money(cost.micros())),
        text(units.join(" + ")),
    ]
}

/// The names of what [`waiting`] gives.
pub(crate) const WAITING: [&str; 2] = ["waiting_seconds", "waiting_cost_usd"];

/// How long servers waited in a pool, and what that cost.
pub(crate) fn waiting(its: Option<&Waiting>) -> [Cell; 2] {
    let (seconds, cost) = its.map_or((0, Usd::ZERO), |its| (its.seconds, its.cost));
    [Cell::Number(seconds.to_string()), money(cost.micros())]
}

/// A time in UTC, to the second.
fn time(at: Option<Timestamp>) -> Cell {
    text(at.map_or_else(String::new, |at| {
        at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
    }))
}

/// One line for each server that ran in this time, with what it cost in it.
pub(crate) fn servers(book: &Book<'_>, ask: &Ask, seen: Known<'_>) -> Result<Lines, Refusal> {
    let picked = Picked::of(book, ask, seen);
    let mut rows = Vec::new();
    for one in picked.servers() {
        let (record, server) = (one.record, one.server);
        let (amount, seconds) = match one.cost {
            Some(cost) => (
                Some(cost.between(ask.from, ask.to)),
                cost.seconds_between(ask.from, ask.to),
            ),
            None => (None, 0),
        };
        let is_in =
            record.created_at < ask.to && server.gone_at.is_none_or(|gone| gone >= ask.from);
        if !is_in {
            continue;
        }
        let (mut its, mut waited) = (Sum::default(), Waited::default());
        match one.cost {
            Some(cost) => {
                let given = given(one, seen.starters);
                waited.add(one, cost, given, (ask.from, ask.to));
                let hours = seen.hours.get(&record.id).map_or(&[][..], Vec::as_slice);
                if let Some(from) = given.map(|given| given.max(ask.from)) {
                    its.add(one, cost, hours, (from, ask.to.max(from)));
                }
            }
            None => its.miss(),
        }
        let mut row = vec![
            text(record.id.as_str()),
            text(&record.name),
            text(record.project.clone().unwrap_or_default()),
            text(one.account.unwrap_or_default()),
            text(&record.account.provider),
            text(&server.region),
            text(&server.server_type),
            time(server.started_at),
            time(server.gone_at),
            Cell::Number(seconds.to_string()),
            // Empty and never 0 when nobody can tell it.
            amount.map_or_else(|| text(""), |amount| money(amount.micros())),
        ];
        row.extend(idle(its.told()?.as_ref()));
        row.extend(waiting(waited.told()?.as_ref()));
        row.push(text("USD"));
        rows.push(row);
    }
    Ok(Lines {
        head: vec![
            "id",
            "name",
            "project",
            "account",
            "provider",
            "region",
            "type",
            "started_at",
            "gone_at",
            "seconds",
            "cost_usd",
            IDLE[0],
            IDLE[1],
            IDLE[2],
            IDLE[3],
            WAITING[0],
            WAITING[1],
            "currency",
        ],
        rows,
    })
}

/// One line for each bucket, snapshot and image that was there in this time, with what it cost in it.
pub(crate) fn kept(book: &Book<'_>, ask: &Ask, seen: Known<'_>) -> Result<Lines, Refusal> {
    let picked = Picked::of(book, ask, seen);
    let is_in = |one: &&&KeptMoney<'_>| one.was_there(ask.from, ask.to);
    let mut rows = Vec::new();
    for one in picked.kept().iter().filter(is_in) {
        let (record, kept) = (one.record, one.kept);
        rows.push(vec![
            text(record.id.as_str()),
            text(kept.what.word()),
            text(&record.name),
            text(record.project.clone().unwrap_or_default()),
            text(one.account.unwrap_or_default()),
            text(&record.account.provider),
            text(&kept.region),
            time(Some(kept.made_at.unwrap_or(record.created_at))),
            time(kept.gone_at),
            Cell::Number(kept.counts_as().to_string()),
            Cell::Is(one.is_at_most()),
            money(kept.per_gib_month.micros()),
            money(one.between(ask.from, ask.to)?.micros()),
            text("USD"),
        ]);
    }
    Ok(Lines {
        head: vec![
            "id",
            "kind",
            "name",
            "project",
            "account",
            "provider",
            "region",
            "made_at",
            "gone_at",
            "bytes",
            "bytes_is_at_most",
            "usd_per_gib_month",
            "cost_usd",
            "currency",
        ],
        rows,
    })
}

/// One line for each command that began in this time. A command line can hold a secret, so it is written only when
/// somebody asked for the runs.
pub(crate) fn runs(records: &Records, book: &Book<'_>, ask: &Ask, seen: Known<'_>) -> Lines {
    let picked = Picked::of(book, ask, seen);
    let is_meant = |record: &&Record| record.created_at >= ask.from && record.created_at < ask.to;
    let mut rows = Vec::new();
    for record in records.sound.iter().filter(is_meant) {
        let Body::Run(run) = &record.body else {
            continue;
        };
        let mut servers = picked.servers().iter();
        let Some(server) = servers.find(|one| one.record.id == run.server) else {
            continue;
        };
        let seconds = run
            .ended_at
            .map(|end| end.duration_since(record.created_at).as_secs().max(0));
        rows.push(vec![
            text(record.id.as_str()),
            text(run.server.as_str()),
            text(&server.record.name),
            text(record.project.clone().unwrap_or_default()),
            text(run.command.join(" ")),
            time(Some(record.created_at)),
            time(run.ended_at),
            seconds.map_or_else(|| text(""), |its| Cell::Number(its.to_string())),
            run.exit_code
                .map_or_else(|| text(""), |code| Cell::Number(code.to_string())),
        ]);
    }
    Lines {
        head: vec![
            "id",
            "server_id",
            "server",
            "project",
            "command",
            "started_at",
            "ended_at",
            "seconds",
            "exit_code",
        ],
        rows,
    }
}

/// One line for each day.
pub(crate) fn days(
    desk: Desk<'_>,
    book: &Book<'_>,
    ask: &Ask,
    seen: Known<'_>,
) -> Result<Lines, Refusal> {
    let by_day = Ask {
        by: By::Day,
        ..ask.clone()
    };
    let rows = Picked::of(book, &by_day, seen).by_time(desk, &by_day)?;
    let row = |row: ReportRow| {
        let [amount, at_least] = cost(&row);
        let mut cells = vec![
            text(plain(&row.name)),
            Cell::Number(row.servers.to_string()),
            Cell::Number(row.kept.to_string()),
            Cell::Number(row.seconds.to_string()),
            amount,
            at_least,
            money(row.kept_cost.micros()),
        ];
        cells.extend(idle(row.idle.as_ref()));
        cells.extend(waiting(row.waiting.as_ref()));
        cells.push(text("USD"));
        cells
    };
    Ok(Lines {
        head: vec![
            "day",
            "servers",
            "kept",
            "seconds",
            "cost_usd",
            "cost_is_at_least",
            "kept_cost_usd",
            IDLE[0],
            IDLE[1],
            IDLE[2],
            IDLE[3],
            WAITING[0],
            WAITING[1],
            "currency",
        ],
        rows: rows.into_iter().map(row).collect(),
    })
}
