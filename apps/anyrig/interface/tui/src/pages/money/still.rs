//! What costs money on the accounts although no server runs.

use anyrig_money::Thing;
use anyrig_types::words::{clean, cost, price, span};

use crate::{
    pages::{Cx, Details, View, asked, project_cell, refused, sum},
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

const STILL: &str = "still:";

fn id(one: &Thing) -> String {
    format!(
        "{STILL}{}/{}/{}/{}",
        one.account,
        one.region,
        one.kind,
        one.key()
    )
}

pub(in crate::pages) fn still(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.still;
    let mut items = asked(look, "Asking your accounts what they keep.", cx);
    let Some((all, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    let at_least = if all.at_least { "at least " } else { "" };
    items.push(Item::Fact(
        "All together",
        format!(
            "{at_least}{} an hour, {} a month",
            all.per_hour,
            sum(all.per_month, all.at_least)
        ),
        Role::Text,
    ));
    if all.not_priced > 0 {
        let words = format!(
            "{} not in the sum, because nobody knows a price",
            all.not_priced
        );
        items.push(Item::Fact("Not priced", words, Role::Warn));
    }
    for one in &all.looked_in {
        let words = format!("Looked in {}, and in no other region there.", clean(one));
        items.push(Item::Words(words, Role::Dim));
    }
    for one in &all.not_seen {
        let words = format!("▲ {} was not seen, so there may be more.", clean(one));
        items.push(Item::Words(words, Role::Bad));
    }
    items.extend(all.problems.iter().flat_map(refused));
    let columns = vec![
        Column::new("What", 8, 14, 0),
        Column::new("Name", 12, 28, 0),
        Column::new("Per month", 11, 20, 0).right(),
        Column::new("Per hour", 9, 18, 3).right(),
        Column::new("Size", 7, 10, 2).right(),
        Column::new("Age", 7, 9, 4).right(),
        Column::new("Whose", 12, 22, 1),
        Column::new("Project", 7, 18, 7),
        Column::new("Account", 7, 18, 5),
        Column::new("Region", 8, 16, 6),
    ];
    let entries = all.things.iter().map(|one| entry(one, cx)).collect();
    let none = "Nothing beside servers was seen that costs money.";
    let table = Table::new("Still billing", columns, none).entries(entries);
    View {
        blocks: vec![
            Block::Boxed(Boxed::new("", items)),
            Block::Table(table.arranged(cx.find, cx.sort)),
        ],
        beside: true,
    }
}

/// A price that nobody knows says so, and is never nothing.
fn known(amount: Option<(String, u64)>, at_most: bool) -> Cell {
    let at_most = if at_most { "at most " } else { "" };
    match amount {
        Some((words, micros)) => Cell::number(format!("{at_most}{words}"), micros, Role::Text),
        None => Cell::missing("not known"),
    }
}

fn entry(one: &Thing, cx: &Cx<'_>) -> Entry {
    Entry {
        id: id(one),
        cells: vec![
            Cell::words(&one.kind, Role::Text),
            Cell::words(one.title(), Role::Accent),
            known(
                one.per_month.map(|its| (cost(its), its.micros())),
                one.at_most,
            ),
            known(
                one.per_hour.map(|its| (price(its), its.micros())),
                one.at_most,
            ),
            match (&one.size, one.bytes) {
                (Some(size), Some(bytes)) => Cell::number(clean(size), bytes, Role::Dim),
                _ => Cell::missing("—"),
            },
            match one.since {
                Some(at) => {
                    let age = cx.now.duration_since(at);
                    Cell::number(span(age), age.as_secs(), Role::Dim)
                }
                None => Cell::missing("not known"),
            },
            Cell::words(&one.whose, Role::Dim),
            project_cell(one.project.as_deref()),
            Cell::words(&one.account, Role::Dim),
            Cell::words(&one.region, Role::Dim),
        ],
        also: vec![("provider's ID", one.key().to_owned())],
    }
}

pub(in crate::pages) fn details(wanted: &str, cx: &Cx<'_>) -> Option<Details> {
    wanted.strip_prefix(STILL)?;
    let (all, _) = cx.desk.looks.still.said.as_ref()?;
    let one = all.things.iter().find(|one| id(one) == wanted)?;
    let fact = |name, words: &str| Item::Fact(name, clean(words), Role::Text);
    let at_most = if one.at_most { "at most " } else { "" };
    let known = |words: Option<String>| {
        words.map_or_else(|| "not known".to_owned(), |its| format!("{at_most}{its}"))
    };
    let mut items = vec![
        fact("What", &one.kind),
        fact("Per hour", &known(one.per_hour.map(price))),
        fact("Per month", &known(one.per_month.map(cost))),
        fact("Whose", &one.whose),
        fact("State", &one.state),
        fact("Account", &one.account),
        fact("Region", &one.region),
    ];
    let mut ids = vec![("Provider's ID", one.id.as_deref())];
    ids.push(("Record", one.record.as_ref().map(|id| id.as_str())));
    items.extend(
        ids.into_iter()
            .filter_map(|(name, id)| Some(fact(name, id?))),
    );
    items.extend(one.size.iter().map(|size| fact("Size", size)));
    items.extend(one.project.iter().map(|its| fact("Project", its)));
    items.extend(
        one.since
            .map(|at| fact("Since", &cx.times.when(at, cx.now))),
    );
    let says = vec![Item::Words(clean(&one.says), Role::Text)];
    Some(Details {
        title: clean(one.title()),
        blocks: vec![
            Block::Boxed(Boxed::new("On the account", items)),
            Block::Boxed(Boxed::new("Who can end it", says)),
        ],
    })
}
