//! Commands that ran on the servers, and files that went to and from them.

use anyrig_inventory::view::{CopyView, RunView};
use anyrig_types::{
    id::RecordId,
    record::{CopyOutcome, Direction},
    words::{self, clean},
};
use jiff::{SignedDuration, Timestamp};

use super::{Cx, Details, View, project_cell, samples, time_cell, usage};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, By, Cell, Column, Entry, Item, Table},
};

const NO_RUNS: [&str; 2] = [
    "Nothing ran on this server.",
    "Nothing ran on a server yet.",
];
const NO_COPIES: [&str; 2] = [
    "No files went to or from this server.",
    "No files went to or from a server yet.",
];

pub(super) fn commands(cx: &Cx<'_>) -> View {
    let table = run_table("Commands", cx.snapshot.runs.iter(), true, cx);
    View::table(table, cx, Vec::new())
}

pub(super) fn commands_of(server: &str, cx: &Cx<'_>) -> Table {
    let runs = cx.snapshot.runs.iter();
    let its = runs.filter(|run| run.server.as_str() == server);
    run_table("Its commands", its, false, cx)
}

/// The newest few, for the first page.
pub(super) fn last(most: usize, cx: &Cx<'_>) -> Table {
    let runs = cx.snapshot.runs.iter().take(most);
    run_table("Last commands", runs, true, cx)
}

/// How a run stands, by its sign and word.
fn result(run: &RunView) -> (String, Role, i128) {
    match (run.ended_at, run.exit_code) {
        (_, Some(0)) => ("✓ done".to_owned(), Role::Good, 0),
        (_, Some(code)) => (format!("✗ exit {code}"), Role::Bad, 3),
        (Some(_), None) => ("? not known".to_owned(), Role::Warn, 2),
        (None, None) if run.may_still_run => ("? may run".to_owned(), Role::Warn, 2),
        (None, None) => ("● running".to_owned(), Role::Info, 1),
    }
}

fn command(run: &RunView) -> String {
    clean(&run.command.join(" "))
}

fn run_table<'a>(
    title: &'static str,
    runs: impl Iterator<Item = &'a RunView>,
    with_server: bool,
    cx: &Cx<'_>,
) -> Table {
    let mut columns = vec![
        Column::new("Result", 12, 12, 0),
        Column::new("Command", 14, 60, 0),
        Column::new("Took", 9, 9, 1).right(),
        Column::new("Started", 18, 18, 2),
    ];
    if with_server {
        columns.insert(2, Column::new("Server", 8, 26, 3));
        columns.insert(3, Column::new("Project", 6, 18, 4));
    }
    let entries = runs.map(|run| {
        let (word, role, order) = result(run);
        let mut cells = vec![
            Cell {
                text: word,
                role,
                by: By::Number(order),
            },
            Cell::words(&command(run), Role::Text),
            run.took(cx.now).map_or_else(
                || Cell::missing("not known"),
                |took| Cell::number(words::span(took), took.as_secs(), Role::Text),
            ),
            time_cell(run.started_at, cx),
        ];
        if with_server {
            cells.insert(2, server_cell(run.server_name.as_deref()));
            cells.insert(3, project_cell(run.project.as_deref()));
        }
        Entry {
            id: run.id.to_string(),
            cells,
            also: vec![
                ("name", run.name.clone()),
                ("record", run.id.to_string()),
                ("server's record", run.server.to_string()),
            ],
        }
    });
    Table::new(title, columns, NO_RUNS[usize::from(with_server)]).entries(entries.collect())
}

fn server_cell(name: Option<&str>) -> Cell {
    name.map_or_else(
        || Cell::missing("not known"),
        |name| Cell::words(name, Role::Dim),
    )
}

pub(super) fn copies(cx: &Cx<'_>) -> View {
    let table = copy_table("Copies", cx.snapshot.copies.iter(), true, cx);
    View::table(table, cx, Vec::new())
}

pub(super) fn copies_of(server: &str, cx: &Cx<'_>) -> Table {
    let copies = cx.snapshot.copies.iter();
    let its = copies.filter(|copy| copy.server.as_str() == server);
    copy_table("Its copies", its, false, cx)
}

const fn way(direction: Direction) -> &'static str {
    match direction {
        Direction::Push => "→ to it",
        Direction::Pull => "← from it",
    }
}

/// How a copy stands, by its sign and word.
const fn copy_result(copy: &CopyView) -> (&'static str, Role, i128) {
    match (copy.outcome, copy.ended_at) {
        (Some(CopyOutcome::Whole), _) => ("✓ whole", Role::Good, 0),
        (Some(CopyOutcome::BrokenOff), _) => ("✗ broke off", Role::Bad, 3),
        (Some(CopyOutcome::NotKnown), _) | (None, Some(_)) => ("? not known", Role::Warn, 2),
        (None, None) => ("● going on", Role::Info, 1),
    }
}

fn copy_table<'a>(
    title: &'static str,
    copies: impl Iterator<Item = &'a CopyView>,
    with_server: bool,
    cx: &Cx<'_>,
) -> Table {
    let mut columns = vec![
        Column::new("Result", 12, 12, 0),
        Column::new("Way", 9, 9, 0),
        Column::new("From", 10, 44, 0),
        Column::new("To", 10, 44, 0),
        Column::new("Size", 10, 10, 1).right(),
        Column::new("Started", 18, 18, 2),
    ];
    if with_server {
        columns.insert(2, Column::new("Server", 8, 26, 3));
    }
    let entries = copies.map(|copy| {
        let (word, role, order) = copy_result(copy);
        let mut cells = vec![
            Cell {
                text: word.to_owned(),
                role,
                by: By::Number(order),
            },
            Cell::words(way(copy.direction), Role::Dim),
            Cell::words(&copy.from, Role::Text),
            Cell::words(&copy.to, Role::Text),
            match (copy.bytes, copy.ended_at) {
                (Some(bytes), _) => Cell::number(words::bytes(bytes), bytes, Role::Text),
                (None, None) => Cell::missing("going on"),
                (None, Some(_)) => Cell::missing("not known"),
            },
            time_cell(copy.started_at, cx),
        ];
        if with_server {
            cells.insert(2, server_cell(copy.server_name.as_deref()));
        }
        Entry {
            id: copy.id.to_string(),
            cells,
            also: vec![
                ("record", copy.id.to_string()),
                ("server's record", copy.server.to_string()),
            ],
        }
    });
    Table::new(title, columns, NO_COPIES[usize::from(with_server)]).entries(entries.collect())
}

/// The facts that a run and a copy share.
fn shared(
    server: &RecordId,
    name: Option<&str>,
    from: Timestamp,
    (end, took): (Result<Timestamp, &str>, Option<SignedDuration>),
    cx: &Cx<'_>,
) -> Vec<Item> {
    let (name, role) = name.map_or_else(
        || (format!("{server}, which has no record any more"), Role::Dim),
        |name| (clean(name), Role::Text),
    );
    let ended = end.map_or_else(ToOwned::to_owned, |at| cx.times.whole(at));
    let took = took.map_or_else(|| "not known".to_owned(), words::span);
    vec![
        Item::Fact("Server", name, role),
        Item::Fact("Started", cx.times.whole(from), Role::Text),
        Item::Fact("Ended", ended, Role::Text),
        Item::Fact("Took", took, Role::Text),
    ]
}

pub(super) fn run_details(id: &str, cx: &Cx<'_>) -> Option<Details> {
    let mut runs = cx.snapshot.runs.iter();
    let run = runs.find(|run| run.id.as_str() == id)?;
    let (word, role, _) = result(run);
    let mut items = vec![
        Item::Fact("Result", word, role),
        Item::Fact("Command", command(run), Role::Text),
    ];
    let name = run.server_name.as_deref();
    let end = (run.end(), run.took(cx.now));
    items.extend(shared(&run.server, name, run.started_at, end, cx));
    if let Some(why) = run.why() {
        items.push(Item::Fact("What happened", why.to_owned(), Role::Text));
    }
    if let Some(end) = run.ends_at.filter(|_| run.ended_at.is_none()) {
        items.push(Item::Fact("Its limit", cx.times.whole(end), Role::Text));
    }
    if run.is_own() {
        let cost = run.cost.map_or_else(|| "not known".to_owned(), words::cost);
        let cost = format!("{cost}, by your own price. No provider bills it");
        items.push(Item::Fact("Cost", cost, Role::Text));
    }
    for (name, fact) in [
        ("Folder there", &run.folder),
        ("Project", &run.project),
        ("Output", &run.stdout),
        ("Errors", &run.stderr),
    ] {
        if let Some(fact) = fact {
            items.push(Item::Fact(name, clean(fact), Role::Text));
        }
    }
    items.push(Item::Fact("Record", run.id.to_string(), Role::Text));
    let mut blocks = vec![Block::Boxed(Boxed::new("Command", items))];
    blocks.extend(samples::blocks(run, cx));
    if run.ended_at.is_some() {
        blocks.extend(usage::of_run(run, cx));
    }
    Some(Details {
        title: clean(&run.name),
        blocks,
    })
}

pub(super) fn copy_details(id: &str, cx: &Cx<'_>) -> Option<Details> {
    let mut copies = cx.snapshot.copies.iter();
    let copy = copies.find(|copy| copy.id.as_str() == id)?;
    let size = match (copy.bytes, copy.ended_at) {
        (Some(bytes), _) => format!("{} ({bytes} bytes)", words::bytes(bytes)),
        (None, None) => "it still goes on".to_owned(),
        (None, Some(_)) => "not known".to_owned(),
    };
    let (word, role, _) = copy_result(copy);
    let (from, to) = match copy.direction {
        Direction::Push => ("this computer", "the server"),
        Direction::Pull => ("the server", "this computer"),
    };
    let mut items = vec![
        Item::Fact("Result", word.to_owned(), role),
        Item::Fact(
            "From",
            format!("{} on {from}", clean(&copy.from)),
            Role::Text,
        ),
        Item::Fact("To", format!("{} on {to}", clean(&copy.to)), Role::Text),
        Item::Fact("Size", size, Role::Text),
    ];
    if let Some(files) = copy.files {
        items.push(Item::Fact("Files", files.to_string(), Role::Text));
    }
    let name = copy.server_name.as_deref();
    let took = copy
        .ended_at
        .unwrap_or(cx.now)
        .duration_since(copy.started_at);
    let end = (copy.ended_at.ok_or("not yet"), Some(took));
    items.extend(shared(&copy.server, name, copy.started_at, end, cx));
    if let Some(project) = &copy.project {
        items.push(Item::Fact("Project", clean(project), Role::Text));
    }
    items.push(Item::Fact("Record", copy.id.to_string(), Role::Text));
    let place = clean(&copy.from);
    Some(Details {
        title: format!("Copy of {place}"),
        blocks: vec![Block::Boxed(Boxed::new("Copy", items))],
    })
}
