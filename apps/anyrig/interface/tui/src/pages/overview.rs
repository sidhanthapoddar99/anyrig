//! The first page: what runs, what it costs, and what needs a person.

use anyrig_inventory::view::{Span, WaitingView};
use anyrig_types::words;
use ratatui::text::{Line, Span as Words};

use super::{Cx, View, jobs, problems, runs, servers, service, spending};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Item, SET_ASIDE, Tile, USED},
};

const LAST_RUNS: usize = 8;
/// So many notices stand here. All of them are on the page of the problems.
const NOTICES: usize = 3;

pub(super) fn overview(cx: &Cx<'_>) -> View {
    let mut blocks = vec![Block::Tiles(vec![
        running(cx),
        used("Last 24 hours", Span::Day, cx),
        used("This month", Span::Month, cx),
        attention(cx),
    ])];
    let snapshot = cx.snapshot;
    // A record that cannot be read proves that something has run here.
    let is_new = snapshot.servers.is_empty()
        && snapshot.open_servers == 0
        && snapshot.kept.is_empty()
        && snapshot.kept_text().is_none()
        && !snapshot.spending.at_least
        && snapshot.accounts.is_empty()
        && snapshot.own_servers.is_empty();
    if is_new && super::config_error(cx).is_none() {
        blocks.push(first_steps(cx));
        return View::of(blocks);
    }
    blocks.extend(problems::notices(cx, NOTICES));
    if !snapshot.waiting.is_empty() {
        let line = |one: &WaitingView| {
            let words = format!("{}. Nobody has taken them yet.", one.text);
            Item::Words(words, Role::Text)
        };
        blocks.push(Block::Boxed(Boxed::new(
            "Pools",
            snapshot.waiting.iter().map(line).collect(),
        )));
    }
    if let Some(kept) = snapshot.kept_text() {
        let words = format!(
            "Still billing without a server: {kept}. Press 4 to see it, and look under Spending for all that bills."
        );
        blocks.push(Block::Boxed(Boxed::new(
            "",
            vec![Item::Words(words, Role::Text)],
        )));
    }
    blocks.push(Block::Table(servers::open(cx)));
    blocks.extend(service::note(cx));
    blocks.push(Block::Pair(Box::new([
        spending::chart(cx),
        Block::Table(runs::last(LAST_RUNS, cx)),
    ])));
    View::of(blocks)
}

fn running(cx: &Cx<'_>) -> Tile {
    let open = cx.snapshot.open_servers;
    let (words, role) = if open == 0 {
        ("○ none".to_owned(), Role::Dim)
    } else {
        (format!("● {}", words::count(open, "server")), Role::Good)
    };
    let second = if open == 0 {
        "no open server".to_owned()
    } else {
        super::per_hour(cx)
    };
    Tile::words(
        "Running",
        Line::styled(words, cx.theme.style(role)),
        Line::styled(second, cx.theme.style(Role::Dim)),
    )
}

fn used(title: &'static str, span: Span, cx: &Cx<'_>) -> Tile {
    let theme = cx.theme;
    let Some(limit) = spending::shared(cx, span) else {
        let words = Line::styled("not known", theme.style(Role::Dim));
        return Tile::words(title, words, Line::default());
    };
    let (used, cap) = spending::of_cap(limit, cx);
    match spending::parts_of(limit) {
        Some(parts) => {
            let first = Line::from(vec![
                Words::styled(used, theme.bold()),
                Words::styled(format!(" {cap}"), theme.style(Role::Dim)),
            ]);
            let sign = if limit.at_least { "≥ " } else { "" };
            let aside = words::cost(limit.reserved);
            let signs = format!("{USED} spent  {SET_ASIDE} {sign}{aside} set aside");
            Tile::bar(
                title,
                first,
                parts,
                Line::styled(signs, theme.style(Role::Dim)),
            )
        }
        None => Tile::words(
            title,
            Line::styled(used, theme.bold()),
            Line::styled(cap, theme.style(Role::Dim)),
        ),
    }
}

fn attention(cx: &Cx<'_>) -> Tile {
    let (problems, failed) = (cx.snapshot.problems.len(), jobs::failed(cx));
    let count = words::count(problems, "problem");
    let (first, role, second) = match (problems, failed) {
        (0, 0) => ("✓ nothing".to_owned(), Role::Good, "no known problem"),
        (_, 0) => (format!("▲ {count}"), Role::Bad, "press H to see more"),
        // Such as a start that failed, whose server may still cost money.
        (0, _) => (
            format!("▲ {failed} failed"),
            Role::Bad,
            "press 2 to see more",
        ),
        _ => (
            format!("▲ {count}, {failed} failed"),
            Role::Bad,
            "press H and 2 to see more",
        ),
    };
    Tile::words(
        "Needs attention",
        Line::styled(first, cx.theme.style(role)),
        Line::styled(second, cx.theme.style(Role::Dim)),
    )
}

/// What a person does first on a new computer.
fn first_steps(cx: &Cx<'_>) -> Block {
    let file = anyrig_types::words::clean(&cx.snapshot.settings.file);
    let steps = [
        (
            "1. Set a cap",
            "Under Settings, Defaults and caps. No server can then start past it. Press 0.".to_owned(),
        ),
        (
            "2. Name an account",
            "Under Accounts you find the lines to write. anyrig uses the login that the provider's own \
             program holds, and never keeps it. Press 7."
                .to_owned(),
        ),
        (
            "3. Your own servers",
            "Machines that you reach over ssh go into the same file. Press 7, then Tab.".to_owned(),
        ),
    ];
    let mut items = vec![
        Item::Words(
            "This computer has no account and no server yet. This is what to do first:".to_owned(),
            Role::Text,
        ),
        Item::Gap,
    ];
    for (name, words) in steps {
        items.push(Item::Words(name.to_owned(), Role::Accent));
        items.push(Item::Words(words, Role::Dim));
        items.push(Item::Gap);
    }
    items.push(Item::Fact("The file", file, Role::Text));
    Block::Boxed(Boxed::new("Begin here", items))
}
