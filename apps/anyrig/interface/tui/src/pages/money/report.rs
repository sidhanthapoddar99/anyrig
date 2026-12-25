//! Where the time and the money of this month went.

use anyrig_money::{Idle, Net, Report, ReportRow};
use anyrig_types::words::{clean, cost, hours};

use crate::{
    pages::{Cx, View, asked, sum},
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

/// The grouping with a row for each server.
const SERVERS: &str = "server";

pub(in crate::pages) fn report(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.report;
    let mut items = asked(look, "Adding it up.", cx);
    let Some((reports, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    if let Some(first) = reports.first() {
        items.push(Item::Fact(
            "This month",
            sum(first.total.cost, first.at_least),
            Role::Text,
        ));
        items.push(Item::Fact("Time", hours(first.total.seconds), Role::Text));
        let idle = first.total.idle.as_ref();
        let words = idle.map_or_else(
            || "not known".to_owned(),
            |its| format!("{}, for {}", its.time_words, its.cost_words),
        );
        items.push(Item::Fact("Idle", words, Role::Text));
        let waited = first.total.waiting.as_ref();
        items.extend(waited.map(|its| Item::Fact("Waited in pools", its.text.clone(), Role::Text)));
        items.push(Item::Fact("Cut in", clean(&first.zone), Role::Dim));
        if first.at_least {
            let words = "▲ The cost of something cannot be told, so the sums are the least it can be. To see the past ones: anyrig cost --not-known";
            items.push(Item::Words(words.to_owned(), Role::Warn));
        }
    }
    let how = "Another month, another grouping, or a file: anyrig report --month 2026-12 --by day \
               --export december.csv";
    items.push(Item::Words(how.to_owned(), Role::Dim));
    let mut blocks = vec![Block::Boxed(Boxed::new("", items))];
    let mut tables: Vec<_> = reports.iter().map(|one| table(one, cx)).collect();
    // The one that a person sorts, such as by the idle time.
    if let Some(at) = reports.iter().position(|one| one.by == SERVERS) {
        let servers = tables.remove(at);
        blocks.push(Block::Table(servers.arranged(cx.find, cx.sort)));
    }
    blocks.extend(tables.into_iter().map(|one| Block::Table(one.still())));
    View::of(blocks)
}

fn table(report: &Report, cx: &Cx<'_>) -> Table {
    let columns = vec![
        Column::new("Name", 12, 34, 0),
        Column::new("Servers", 7, 7, 6).right(),
        Column::new("Time", 8, 11, 5).right(),
        Column::new("Cost", 14, 22, 0).right(),
        Column::new("Of it kept", 10, 12, 1).right(),
        Column::new("Idle", 9, 20, 3).right(),
        Column::new("Idle cost", 9, 34, 4).right(),
        Column::new("In a pool", 9, 34, 6).right(),
        Column::new("Month before", 12, 14, 7).right(),
        Column::new("Units", 8, 26, 8).right(),
        Column::new("The bill", 9, 12, 2).right(),
    ];
    let by = &report.by;
    let entries = report.rows.iter().map(|one| entry(by, one)).collect();
    Table::new(
        format!("By {}", clean(by)),
        columns,
        "Nothing ran and nothing was kept this month.",
    )
    .entries(entries)
    .note(cx.times.month(cx.now))
}

fn entry(by: &str, one: &ReportRow) -> Entry {
    let units: Vec<_> = one.units.iter().map(|its| its.text.as_str()).collect();
    let or_none = |words: Option<String>| match words {
        Some(words) => Cell::words(&words, Role::Dim),
        None => Cell::missing("—"),
    };
    let idle = |words: fn(&Idle) -> &String, number: fn(&Idle) -> u64| match &one.idle {
        Some(its) => Cell::number(words(its).clone(), number(its), Role::Dim),
        None => Cell::missing("not known"),
    };
    Entry {
        // The row of a server or of a kept thing opens its own page.
        id: one
            .server
            .as_ref()
            .or(one.kept_id.as_ref())
            .map_or_else(|| format!("report:{by}:{}", one.name), |id| id.to_string()),
        cells: vec![
            Cell::words(&one.name, Role::Text),
            Cell::number(one.servers.to_string(), one.servers as i128, Role::Dim),
            Cell::number(hours(one.seconds), one.seconds, Role::Dim),
            Cell::number(sum(one.cost, one.at_least), one.cost.micros(), Role::Text),
            match one.kept {
                0 => Cell::missing("—"),
                _ => Cell::number(cost(one.kept_cost), one.kept_cost.micros(), Role::Dim),
            },
            idle(|its| &its.time_words, |its| its.seconds),
            idle(|its| &its.cost_words, |its| its.worth.micros()),
            match &one.waiting {
                Some(its) => Cell::number(cost(its.cost), its.cost.micros(), Role::Dim),
                None => Cell::missing("—"),
            },
            or_none(one.before.map(cost)),
            or_none(Some(units.join(" + ")).filter(|text| !text.is_empty())),
            or_none(one.billed.map(Net::text)),
        ],
        also: Vec::new(),
    }
}
