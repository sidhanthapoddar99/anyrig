//! Where the time and the money of this month went.

use anyrig_money::{Net, Report, ReportRow};
use anyrig_types::words::{clean, cost};

use super::hours;
use crate::{
    pages::{Cx, View, asked, sum},
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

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
        let idle = first.total.idle_seconds;
        let idle = idle.map_or_else(|| "not known".to_owned(), hours);
        items.push(Item::Fact("Idle", idle, Role::Text));
        items.push(Item::Fact("Cut in", clean(&first.zone), Role::Dim));
        if first.at_least {
            let words = "▲ The cost of some server cannot be told, so the sums are the least it can be. To see the past ones: anyrig cost --not-known";
            items.push(Item::Words(words.to_owned(), Role::Warn));
        }
    }
    let how = "Another month, another grouping, or a file: anyrig report --month 2026-12 --by day \
               --export december.csv";
    items.push(Item::Words(how.to_owned(), Role::Dim));
    let mut blocks = vec![Block::Boxed(Boxed::new("", items))];
    blocks.extend(reports.iter().map(|one| Block::Table(table(one, cx))));
    View::of(blocks)
}

fn table(report: &Report, cx: &Cx<'_>) -> Table {
    let columns = vec![
        Column::new("Name", 12, 34, 0),
        Column::new("Servers", 7, 7, 4).right(),
        Column::new("Time", 8, 11, 2).right(),
        Column::new("Cost", 14, 22, 0).right(),
        Column::new("Month before", 12, 14, 3).right(),
        Column::new("Units", 8, 26, 5).right(),
        Column::new("The bill", 9, 12, 1).right(),
    ];
    let by = &report.by;
    let entries = report.rows.iter().map(|one| entry(by, one)).collect();
    Table::new(
        format!("By {}", clean(by)),
        columns,
        "Nothing ran this month.",
    )
    .entries(entries)
    .still()
    .note(cx.times.month(cx.now))
}

fn entry(by: &str, one: &ReportRow) -> Entry {
    let units: Vec<_> = one.units.iter().map(|its| its.text.as_str()).collect();
    let or_none = |words: Option<String>| match words {
        Some(words) => Cell::words(&words, Role::Dim),
        None => Cell::missing("—"),
    };
    Entry {
        id: format!("report:{by}:{}", one.name),
        cells: vec![
            Cell::words(&one.name, Role::Text),
            Cell::number(one.servers.to_string(), one.servers as i128, Role::Dim),
            Cell::number(hours(one.seconds), one.seconds, Role::Dim),
            Cell::number(sum(one.cost, one.at_least), one.cost.micros(), Role::Text),
            or_none(one.before.map(cost)),
            or_none(Some(units.join(" + ")).filter(|text| !text.is_empty())),
            or_none(one.billed.map(Net::text)),
        ],
        also: Vec::new(),
    }
}
