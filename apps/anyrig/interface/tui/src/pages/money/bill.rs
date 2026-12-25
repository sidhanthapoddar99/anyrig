//! What each provider bills, beside anyrig's own count, with a name for every difference.

use anyrig_money::{Bills, Comparison, NOT_TOLD, Net, State};
use anyrig_types::{
    money::Usd,
    words::{clean, cost},
};

use super::failed;
use crate::{
    pages::{Cx, Details, View, asked, sum},
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

const BILL: &str = "bill:";

pub(in crate::pages) fn bill(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.bills;
    let mut items = vec![Item::Words(
        "The page shows the bill that was read last. Only r asks the providers, and some charge for it."
            .to_owned(),
        Role::Dim,
    )];
    items.extend(asked(look, "Reading the bills.", cx));
    let Some((bills, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    if bills.next_question > Usd::ZERO {
        let price = cost(bills.next_question);
        let words = format!("Asking all of them again costs up to {price}.");
        items.push(Item::Words(words, Role::Text));
    }
    if bills.asked_for > Usd::ZERO {
        let words = format!(
            "Asking has cost up to {} this month.",
            cost(bills.asked_for)
        );
        items.push(Item::Words(words, Role::Dim));
    }
    let problems = bills.accounts.iter();
    let problems = problems.filter_map(|one| Some((one.account.as_str(), one.problem.as_ref()?)));
    items.extend(failed("No answer about the bill", problems));
    View {
        blocks: vec![
            Block::Boxed(Boxed::new("", items)),
            Block::Table(table(bills).arranged(cx.find, cx.sort)),
        ],
        beside: true,
    }
}

fn table(bills: &Bills) -> Table {
    let columns = vec![
        Column::new("Account", 10, 24, 0),
        Column::new("anyrig's count", 14, 22, 0).right(),
        Column::new("The bill", 10, 14, 0).right(),
        Column::new("Difference", 10, 14, 1).right(),
        Column::new("State", 10, 14, 0),
        Column::new("Provider", 8, 16, 3),
    ];
    let entries = bills.accounts.iter().map(entry).collect();
    let none = "No account is set up, so there is no bill.";
    Table::new("Real bill", columns, none)
        .entries(entries)
        .note(clean(&bills.title))
}

/// A bill that nobody has is never shown as nothing.
fn net(amount: Option<Net>, words: fn(Net) -> String) -> Cell {
    match amount {
        None => Cell::missing("—"),
        Some(amount) => {
            let number = i128::from(amount.amount.micros());
            let number = if amount.is_less { -number } else { number };
            Cell::number(words(amount), number, Role::Text)
        }
    }
}

const fn role(state: State) -> Role {
    match state {
        State::Compared => Role::Good,
        State::NotFinal => Role::Text,
        State::TagNotOn => Role::Warn,
        State::NotAsked | State::Cannot => Role::Dim,
    }
}

fn entry(one: &Comparison) -> Entry {
    Entry {
        id: format!("{BILL}{}", one.account),
        cells: vec![
            Cell::words(&one.account, Role::Accent),
            Cell::number(
                sum(one.counted, one.at_least),
                one.counted.micros(),
                Role::Text,
            ),
            net(one.billed, Net::text),
            net(one.difference, Net::signed),
            Cell::words(&one.word, role(one.state)),
            Cell::words(&one.provider, Role::Dim),
        ],
        also: Vec::new(),
    }
}

pub(in crate::pages) fn details(wanted: &str, cx: &Cx<'_>) -> Option<Details> {
    let account = wanted.strip_prefix(BILL)?;
    let (bills, _) = cx.desk.looks.bills.said.as_ref()?;
    let one = bills.accounts.iter().find(|one| one.account == account)?;
    let fact = |name, words: String| Item::Fact(name, clean(&words), Role::Text);
    let mut items = vec![
        Item::Words(clean(&one.says), role(one.state)),
        Item::Gap,
        fact("anyrig's count", sum(one.counted, one.at_least)),
    ];
    items.extend(one.billed.map(|its| fact("The bill", its.text())));
    items.extend(one.difference.map(|its| fact("Difference", its.signed())));
    items.extend(one.not_ours.map(|its| fact("Not anyrig's", cost(its))));
    if let Some(other) = one.not_told.filter(|other| *other > Usd::ZERO) {
        items.push(fact("Not explained, no tag", cost(other)));
        items.push(Item::Words(NOT_TOLD.to_owned(), Role::Dim));
    }
    items.extend(one.whole.map(|its| fact("Whole account", its.text())));
    let time = |at| cx.times.when(at, cx.now);
    items.extend(one.counted_until.map(|at| fact("Counted until", time(at))));
    items.extend(one.read_at.map(|at| fact("It said so", time(at))));
    items.push(fact("Month cut in", one.zone.clone()));
    if let Some(price) = one.question_cost {
        items.push(fact("One question", format!("up to {}", cost(price))));
    }
    if let Some(fix) = &one.fix {
        items.push(Item::Gap);
        items.push(Item::Words(
            format!("To fix it: {}", clean(fix)),
            Role::Text,
        ));
    }
    let mut blocks = vec![Block::Boxed(Boxed::new(bills.title.clone(), items))];
    if !one.gaps.is_empty() {
        let gaps = one.gaps.iter().flat_map(|gap| {
            let head = format!("{}  {}", gap.amount.signed(), gap.title);
            [
                Item::Words(head, Role::Text),
                Item::Words(clean(&gap.says), Role::Dim),
            ]
        });
        let gaps = gaps.collect();
        blocks.push(Block::Boxed(Boxed::new("Where the difference is", gaps)));
    }
    blocks.push(Block::Table(things(one)));
    Some(Details {
        title: clean(&one.account),
        blocks,
    })
}

fn things(one: &Comparison) -> Table {
    let columns = vec![
        Column::new("Name", 10, 30, 0),
        Column::new("What", 6, 10, 1),
        Column::new("Counted", 9, 12, 0).right(),
        Column::new("Billed", 9, 12, 0).right(),
    ];
    let amount = |amount: Option<Usd>, none| match amount {
        Some(its) => Cell::number(cost(its), its.micros(), Role::Text),
        None => Cell::missing(none),
    };
    let entries = one.things.iter().map(|its| Entry {
        id: its.id.to_string(),
        cells: vec![
            Cell::words(&its.name, Role::Accent),
            Cell::words(&its.kind, Role::Dim),
            amount(its.counted, "not known"),
            amount(its.billed, "no line"),
        ],
        also: Vec::new(),
    });
    Table::new(
        "Each one",
        columns,
        "Nothing ran and nothing was kept there this month.",
    )
    .entries(entries.collect())
    .still()
}
