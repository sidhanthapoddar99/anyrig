//! Servers that run, and those that ran.

use anyrig_inventory::{standing::Standing, view::ServerView};
use anyrig_types::{id::RecordId, words};

use super::{
    Cx, View, cost_cell, jobs, project_cell,
    server::{account, order, role},
    service, time_cell,
};
use crate::{
    theme::Role,
    widgets::{By, Cell, Column, Entry, Table},
};

const NONE_RUN: &str = "anyrig has no open server.";
const NONE_READABLE: &str = "No open server can be read. Press H to see what to do.";

pub(super) fn running(cx: &Cx<'_>) -> View {
    let after = service::note(cx).into_iter().chain(jobs::list(cx));
    View::table(open(cx), cx, after.collect())
}

/// Every server that may still cost money.
pub(super) fn open(cx: &Cx<'_>) -> Table {
    let servers = cx.snapshot.servers.iter().filter(|server| server.open);
    let entries: Vec<_> = servers.map(|server| open_entry(server, cx)).collect();
    let hidden = cx.snapshot.open_servers.saturating_sub(entries.len());
    let (none, note) = if hidden == 0 {
        (NONE_RUN, String::new())
    } else {
        (NONE_READABLE, format!("{hidden} more cannot be read"))
    };
    let picked = cx.desk.picked.len();
    let note = match (picked, note.is_empty()) {
        (0, _) => note,
        (_, true) => format!("{picked} picked"),
        (_, false) => format!("{picked} picked · {note}"),
    };
    Table::new("Running", columns(), none)
        .entries(entries)
        .note(note)
}

/// The servers of a group, also those that are gone.
pub(super) fn of_a_group(ids: &[RecordId], cx: &Cx<'_>) -> Table {
    let find = |id: &RecordId| cx.snapshot.servers.iter().find(|one| one.id == *id);
    let its = ids.iter().filter_map(find);
    let entries = its.map(|server| open_entry(server, cx)).collect();
    Table::new("Its servers", columns(), "None of them can be read.").entries(entries)
}

fn columns() -> Vec<Column> {
    vec![
        Column::new("State", 15, 15, 0),
        Column::new("Name", 10, 30, 0),
        Column::new("Project", 6, 18, 6),
        Column::new("Type", 14, 20, 5),
        Column::new("Provider", 6, 14, 7),
        Column::new("Region", 6, 16, 8),
        Column::new("Age", 7, 7, 4).right(),
        Column::new("Time left", 10, 10, 0).right(),
        Column::new("Cost", 12, 24, 0).right(),
        Column::new("Per hour", 12, 24, 3).right(),
    ]
}

fn open_entry(server: &ServerView, cx: &Cx<'_>) -> Entry {
    let standing = Standing::of(server, cx.now);
    let (age, left) = (
        server
            .gone_at
            .unwrap_or(cx.now)
            .duration_since(server.begin()),
        server.end().duration_since(cx.now),
    );
    let seconds = i128::from(left.as_secs());
    let left = match standing {
        Standing::Gone => Cell::missing("—"),
        _ if server.proved_end.is_none() => Cell::missing("not proved"),
        Standing::PastItsEnd => Cell::number("none".to_owned(), seconds, Role::Bad),
        Standing::Ending if !left.is_positive() => {
            Cell::number("none".to_owned(), seconds, Role::Warn)
        }
        _ => Cell::number(words::span(left), seconds, Role::Text),
    };
    Entry {
        id: server.id.to_string(),
        cells: vec![
            state_cell(standing),
            name_cell(server, cx),
            project_cell(server.project.as_deref()),
            Cell::words(&server.server_type, Role::Text),
            Cell::words(&server.provider, Role::Dim),
            Cell::words(&server.region, Role::Dim),
            Cell::number(words::span(age), age.as_secs(), Role::Text),
            left,
            cost_cell(server.cost_so_far),
            Cell::number(
                server.price.clone(),
                server.price_per_hour.micros(),
                Role::Dim,
            ),
        ],
        also: also(server),
    }
}

/// A server that was picked has a sign before its name.
fn name_cell(server: &ServerView, cx: &Cx<'_>) -> Cell {
    let mut cell = Cell::words(&server.name, Role::Accent);
    if cx.desk.picked.contains(server.id.as_str()) {
        cell.text = format!("☑ {}", cell.text);
    }
    cell
}

pub(super) fn past(cx: &Cx<'_>) -> View {
    let servers = cx.snapshot.servers.iter().filter(|server| !server.open);
    let columns = vec![
        Column::new("Started", 18, 18, 0),
        Column::new("Name", 10, 30, 0),
        Column::new("Project", 6, 18, 5),
        Column::new("Type", 14, 20, 4),
        Column::new("Account", 6, 18, 6),
        Column::new("Provider", 6, 14, 7),
        Column::new("Region", 6, 16, 8),
        Column::new("Ran for", 9, 9, 0).right(),
        Column::new("Cost", 12, 24, 0).right(),
    ];
    let entries = servers.map(|server| {
        let ran = server
            .gone_at
            .map(|gone| gone.duration_since(server.begin()));
        Entry {
            id: server.id.to_string(),
            cells: vec![
                time_cell(server.begin(), cx),
                Cell::words(&server.name, Role::Accent),
                project_cell(server.project.as_deref()),
                Cell::words(&server.server_type, Role::Text),
                Cell::words(&account(server), Role::Dim),
                Cell::words(&server.provider, Role::Dim),
                Cell::words(&server.region, Role::Dim),
                ran.map_or_else(
                    || Cell::missing("not known"),
                    |ran| Cell::number(words::span(ran), ran.as_secs(), Role::Text),
                ),
                cost_cell(server.cost_so_far),
            ],
            also: also(server),
        }
    });
    let table = Table::new("Past servers", columns, "No server ran before.");
    View::table(table.entries(entries.collect()), cx, Vec::new())
}

fn state_cell(standing: Standing) -> Cell {
    Cell {
        text: standing.word().to_owned(),
        role: role(standing),
        by: By::Number(order(standing)),
    }
}

/// What a search finds without a column for it.
fn also(server: &ServerView) -> Vec<(&'static str, String)> {
    let labels = server
        .labels
        .iter()
        .map(|(name, value)| ("label", format!("{name}={value}")));
    [
        ("description", server.description.clone()),
        ("account", server.account.clone().unwrap_or_default()),
        ("profile", server.profile.clone()),
        (
            "provider's ID",
            server.provider_id.clone().unwrap_or_default(),
        ),
        ("record", server.id.to_string()),
    ]
    .into_iter()
    .chain(labels)
    .collect()
}
