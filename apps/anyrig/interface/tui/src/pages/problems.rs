//! What is wrong, and how to fix it.

use anyrig_types::words;

use super::{Cx, View, refused};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Item},
};

pub(super) fn problems(cx: &Cx<'_>) -> View {
    let problems = &cx.snapshot.problems;
    if problems.is_empty() {
        let items = vec![
            Item::Words("✓ Nothing is wrong.".to_owned(), Role::Good),
            Item::Words(
                "An error in the settings, a record that cannot be read, and a server that may cost money while \
                 nothing ends it would stand here."
                    .to_owned(),
                Role::Dim,
            ),
        ];
        let mut blocks = vec![Block::Boxed(Boxed::new("Problems", items))];
        blocks.extend(notices(cx));
        return View::of(blocks);
    }
    let all = problems.len();
    let boxes = problems.iter().enumerate().map(|(at, problem)| {
        let mut items = refused(&problem.refusal);
        let server = problem.server.as_ref().and_then(|id| {
            let mut servers = cx.snapshot.servers.iter();
            servers.find(|server| server.id == *id)
        });
        if let Some(server) = server {
            items.push(Item::Gap);
            items.push(Item::Row(crate::widgets::Row {
                id: Some(server.id.to_string()),
                name: format!("See {}", anyrig_types::words::clean(&server.name)),
                what: "",
                value: ratatui::text::Line::styled(
                    words::price(server.price_per_hour),
                    cx.theme.style(Role::Dim),
                ),
            }));
        }
        let title = format!("Problem {} of {all}", at + 1);
        Block::Boxed(Boxed::new(title, items).note(problem.refusal.cause.name()))
    });
    View::of(boxes.chain(notices(cx)).collect())
}

/// What is worth a word although nothing is wrong. Nothing when there is none.
pub(super) fn notices(cx: &Cx<'_>) -> Option<Block> {
    let all = &cx.snapshot.notices;
    let items = all.iter().flat_map(|notice| {
        [
            Item::Words(format!("○ {}.", notice.message), Role::Warn),
            Item::Words(notice.fix.clone(), Role::Dim),
        ]
    });
    (!all.is_empty()).then(|| Block::Boxed(Boxed::new("Worth a look", items.collect())))
}
