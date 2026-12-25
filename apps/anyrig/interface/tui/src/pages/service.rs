//! Whether the background service runs, and what it does.

use anyrig_types::words::{clean, span};

use super::{Cx, View};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

const NEVER: &str =
    "Every server ends by itself, whether the service runs or not. It only looks sooner.";

pub(super) fn service(cx: &Cx<'_>) -> View {
    let service = &cx.snapshot.service;
    let fact = |label, words: &str| Item::Fact(label, clean(words), Role::Text);
    let (sign, role) = match (service.runs, &service.note) {
        (true, _) => ("●", Role::Good),
        (false, None) => ("○", Role::Dim),
        (false, Some(_)) => ("▲", Role::Warn),
    };
    let mut items = vec![Item::Words(
        format!("{sign} {}", clean(&service.says)),
        role,
    )];
    // The note says it too.
    let (words, role) = match &service.note {
        Some(note) => (clean(note), Role::Text),
        None => (NEVER.to_owned(), Role::Dim),
    };
    items.push(Item::Words(words, role));
    items.push(Item::Gap);
    if let (true, Some(process)) = (service.runs, service.process) {
        items.push(fact("Process", &process.to_string()));
    }
    if let (true, Some(version)) = (service.runs, &service.version) {
        items.push(fact("Version", version));
    }
    if let (true, Some(at)) = (service.runs, service.started_at) {
        items.push(fact("Started", &cx.times.when(at, cx.now)));
    }
    if let (false, Some(at)) = (service.runs, service.ended_at) {
        items.push(fact("Ended", &cx.times.when(at, cx.now)));
    }
    if let Some(page) = &service.page {
        items.push(fact("Web page", page));
    }
    items.push(fact("What it did", &service.log));
    let command = if service.runs {
        ("Stop it", "anyrig service stop")
    } else {
        ("Start it", "anyrig service start")
    };
    items.push(fact(command.0, command.1));

    let columns = vec![
        Column::new("Work", 27, 27, 0),
        Column::new("Last done", 10, 12, 0),
        Column::new("Next", 8, 10, 1),
        Column::new("Result", 20, 200, 0),
    ];
    let work = service.work.iter().map(|work| {
        let last = work.last.map(|at| cx.now.duration_since(at));
        let next = work.next.map(|at| at.duration_since(cx.now));
        let role = if work.is_well { Role::Text } else { Role::Bad };
        Entry {
            id: format!("work:{}", work.title),
            cells: vec![
                Cell::words(&work.title, Role::Text),
                last.map_or_else(
                    || Cell::missing("not yet"),
                    |ago| Cell::words(&format!("{} ago", span(ago)), Role::Dim),
                ),
                match next {
                    None => Cell::missing("—"),
                    Some(time) if time.is_positive() => {
                        Cell::words(&format!("in {}", span(time)), Role::Dim)
                    }
                    Some(_) => Cell::words("now", Role::Dim),
                },
                Cell::words(&work.says, role),
            ],
            also: Vec::new(),
        }
    });
    let table = Table::new("What it works on", columns, "It has done nothing here yet.");
    View {
        blocks: vec![
            Block::Boxed(Boxed::new("Background service", items)),
            Block::Table(table.entries(work.collect()).arranged(cx.find, cx.sort)),
        ],
        beside: false,
    }
}

/// Said where servers are open and nobody watches them.
pub(super) fn note(cx: &Cx<'_>) -> Option<Block> {
    let note = cx.snapshot.service.note.as_ref()?;
    let items = vec![Item::Words(clean(note), Role::Text)];
    Some(Block::Boxed(Boxed::new("Nobody watches", items)))
}
