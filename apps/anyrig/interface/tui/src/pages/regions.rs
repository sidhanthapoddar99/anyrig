//! Where the accounts can rent, and what is known of the types there.

use anyrig_actions::regions::{RegionView, Regions};
use anyrig_types::words::clean;

use super::{Cx, View, asked};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

pub(super) fn regions(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.regions;
    let mut items = asked(look, "Asking your accounts for their regions.", cx);
    let Some((all, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    items.extend(problems(all));
    let columns = vec![
        Column::new("Region", 12, 24, 0),
        Column::new("Place", 10, 24, 2),
        Column::new("Turned on", 9, 9, 0),
        Column::new("Types", 6, 13, 0).right(),
        Column::new("Cheapest GPU", 14, 34, 1),
        Column::new("Account", 7, 18, 3),
    ];
    let table = Table::new("Regions", columns, "No account named a region.");
    let table = table.entries(all.regions.iter().map(entry).collect());
    let mut blocks = Vec::new();
    if !items.is_empty() {
        blocks.push(Block::Boxed(Boxed::new("", items)));
    }
    blocks.push(Block::Table(table.arranged(cx.find, cx.sort)));
    View::of(blocks)
}

fn problems(all: &Regions) -> impl Iterator<Item = Item> {
    all.asked.iter().filter_map(|one| {
        let why = one.problem.as_ref()?;
        let account = clean(&one.account);
        let words = format!("▲ {account} named no regions. {}. {}", why.message, why.fix);
        Some(Item::Words(words, Role::Bad))
    })
}

fn entry(one: &RegionView) -> Entry {
    let place = [&one.place, &one.country].into_iter().flatten();
    let place: Vec<_> = place.map(String::as_str).collect();
    Entry {
        id: format!("region:{}/{}", one.account, one.name),
        cells: vec![
            Cell::words(&one.name, Role::Accent),
            if place.is_empty() {
                Cell::missing("not known")
            } else {
                Cell::words(&place.join(", "), Role::Dim)
            },
            match one.is_on {
                Some(true) => Cell::words(&one.on, Role::Text),
                Some(false) => Cell::words(&one.on, Role::Dim),
                None => Cell::missing(&one.on),
            },
            match one.types.and_then(|count| i128::try_from(count).ok()) {
                Some(count) => Cell::number(one.types_text.clone(), count, Role::Text),
                None => Cell::missing(&one.types_text),
            },
            match &one.cheapest_gpu {
                Some(gpu) => {
                    let words = clean(&one.cheapest_gpu_text);
                    Cell::number(words, gpu.price_per_hour.micros(), Role::Text)
                }
                None => Cell::missing(&one.cheapest_gpu_text),
            },
            Cell::words(&one.account, Role::Dim),
        ],
        also: vec![("provider", one.provider.clone())],
    }
}
