//! What one type of server cost over the last days.

use anyrig_actions::{
    form::paid,
    jobs::PriceSearch,
    prices::{PriceView, Prices, line},
};
use anyrig_types::{money::Usd, server::Capacity, words::clean};

use super::{Cx, View, asked};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

/// What the typed words ask for. The last word may say how it is paid for, and without one Spot is meant,
/// because a fixed price has hardly a past.
pub(crate) fn search(typed: &str) -> PriceSearch {
    let (what, capacity) = match typed.rsplit_once(' ') {
        Some((what, "on-demand")) => (what, Capacity::OnDemand),
        Some((what, "spot")) => (what, Capacity::Spot),
        _ => (typed, Capacity::Spot),
    };
    PriceSearch {
        what: what.trim().to_owned(),
        capacity: Some(capacity),
        ..PriceSearch::default()
    }
}

pub(super) fn prices(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.prices;
    let how = "Press / and write a type, such as t3.small, or t3.small on-demand. Without that word it is the \
               Spot price.";
    let mut items = vec![Item::Words(how.to_owned(), Role::Dim)];
    items.extend(asked(look, "Asking for the old prices.", cx));
    let Some((past, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    items.extend(past.problems.iter().map(|one| {
        let words = format!("▲ {}: {}", clean(&one.account), one.problem.message);
        Item::Words(words, Role::Bad)
    }));
    View::of(vec![
        Block::Boxed(Boxed::new("", items)),
        Block::Table(table(past, cx)),
    ])
}

fn table(past: &Prices, cx: &Cx<'_>) -> Table {
    let columns = vec![
        Column::new("Region", 10, 22, 0),
        Column::new("Now", 9, 12, 0).right(),
        Column::new("Lowest", 9, 12, 0).right(),
        Column::new("Highest", 9, 12, 1).right(),
        Column::new("The last 30 days", 30, 30, 2),
        Column::new("Taken back", 10, 10, 6),
        Column::new("Account", 7, 18, 3),
        Column::new("Who says it", 11, 20, 4),
    ];
    let title = format!("{}, {}", clean(&past.what), paid(past.capacity));
    let table = Table::new(title, columns, "No account has a price of it.");
    let table = table.entries(past.prices.iter().map(entry).collect());
    // The words are the question here, and nothing to look for in the rows.
    table.arranged("", cx.sort)
}

fn entry(one: &PriceView) -> Entry {
    let price = |amount: Option<Usd>, words: &str| match amount {
        Some(amount) => Cell::number(words.to_owned(), amount.micros(), Role::Text),
        None => Cell::missing(words),
    };
    Entry {
        id: format!("price:{}/{}", one.account, one.region),
        cells: vec![
            Cell::words(&one.region, Role::Accent),
            price(one.now, &one.now_text),
            price(one.lowest, &one.lowest_text),
            price(one.highest, &one.highest_text),
            Cell::words(&line(&one.line), Role::Accent),
            Cell::missing(&one.taken_back),
            Cell::words(&one.account, Role::Dim),
            Cell::words(one.source.word(), Role::Dim),
        ],
        also: vec![("provider", one.provider.clone())],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_word_says_how_it_is_paid_for() {
        let asked = |typed: &str| {
            let search = search(typed);
            (search.what, search.capacity)
        };
        let is = |what: &str, capacity| (what.to_owned(), Some(capacity));
        assert_eq!(asked("t3.small"), is("t3.small", Capacity::Spot));
        assert_eq!(
            asked("t3.small on-demand"),
            is("t3.small", Capacity::OnDemand)
        );
        assert_eq!(asked("1 × RTX 4090"), is("1 × RTX 4090", Capacity::Spot));
    }
}
