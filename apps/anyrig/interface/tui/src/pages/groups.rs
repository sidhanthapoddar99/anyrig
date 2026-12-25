//! Servers that belong together: those with one value of the label `group`.

use anyrig_inventory::view::{GroupView, Snapshot};
use anyrig_types::{
    server::Group,
    words::{self, clean},
};

use super::{Cx, Details, View, cost_cell, servers, sum};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

/// What the ID of a group's row begins with.
const ROW: &str = "group:";

const NONE: &str = "No open servers belong together. Those that are started together do, and those with one value \
                    of the label group.";

pub(super) fn groups(cx: &Cx<'_>) -> View {
    let columns = vec![
        Column::new("Group", 10, 30, 0),
        Column::new("Servers", 9, 9, 0),
        Column::new("Time left", 10, 10, 0).right(),
        Column::new("Cost", 12, 24, 0).right(),
        Column::new("Per hour", 12, 24, 1).right(),
    ];
    let entries = cx.snapshot.groups.iter().map(|group| entry(group, cx));
    let table = Table::new("Groups", columns, NONE).entries(entries.collect());
    View::table(table, cx, Vec::new())
}

/// The group in this row.
pub(crate) fn find<'a>(row: &str, snapshot: &'a Snapshot) -> Option<&'a GroupView> {
    let name = row.strip_prefix(ROW)?;
    snapshot.groups.iter().find(|group| group.name == name)
}

/// How many of its servers are open, and of how many.
fn how_many(group: &GroupView) -> String {
    match group.asked {
        Some(asked) => format!("{} of {asked}", group.open_servers),
        None => group.open_servers.to_string(),
    }
}

fn entry(group: &GroupView, cx: &Cx<'_>) -> Entry {
    let left = group.first_end.duration_since(cx.now);
    let (words, role) = if left.is_positive() {
        (words::span(left), Role::Text)
    } else {
        ("none".to_owned(), Role::Bad)
    };
    let price = group.price_per_hour;
    let servers = cx.snapshot.servers.iter();
    let its = servers.filter(|server| group.servers.contains(&server.id));
    Entry {
        id: format!("{ROW}{}", group.name),
        cells: vec![
            Cell::words(&group.name, Role::Accent),
            Cell::number(how_many(group), group.open_servers as i128, Role::Text),
            Cell::number(words, i128::from(left.as_secs()), role),
            cost_cell(group.cost_so_far),
            Cell::number(words::price(price), price.micros(), Role::Dim),
        ],
        also: its.map(|server| ("server", server.name.clone())).collect(),
    }
}

pub(super) fn details(id: &str, cx: &Cx<'_>) -> Option<Details> {
    let group = find(id, cx.snapshot)?;
    let known = |amount| match amount {
        Some(amount) => (sum(amount, false), Role::Text),
        None => ("not known".to_owned(), Role::Dim),
    };
    let ((cost, cost_role), (most, most_role)) =
        (known(group.cost_so_far), known(group.most_it_can_cost));
    let open = match group.asked {
        Some(asked) => format!("{} open, and {asked} were asked for", group.open_servers),
        None => format!("{} open", group.open_servers),
    };
    let end = cx.times.whole(group.first_end);
    let price = words::price(group.price_per_hour);
    let label = clean(&format!("{}={}", Group::LABEL, group.name));
    let items = vec![
        Item::Fact("Servers", open, Role::Text),
        Item::Fact("The first ends", end, Role::Text),
        Item::Fact("Cost so far", cost, cost_role),
        Item::Fact("Most", format!("{most} until their ends"), most_role),
        Item::Fact("Price", price, Role::Text),
        Item::Fact("Label", label, Role::Text),
    ];
    Some(Details {
        title: clean(&group.name),
        blocks: vec![
            Block::Boxed(Boxed::new("Together", items)),
            Block::Table(servers::of_a_group(&group.servers, cx)),
        ],
    })
}
