//! The foot of the menu: how much of the caps is used, and what an hour costs now.

use anyrig_inventory::view::Span;
use anyrig_types::words;
use ratatui::text::Line;

use crate::{
    app::App,
    pages::spending,
    text,
    theme::Role,
    widgets::{Parts, bar},
};

/// The most there can be, with a warning at both caps.
pub(super) const ROWS: usize = 9;

pub(super) fn lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let Some(cx) = app.level().and_then(|level| app.cx(level)) else {
        return Vec::new();
    };
    let theme = cx.theme;
    let mut lines = Vec::new();
    for (name, span) in [("24 hours", Span::Day), ("Month", Span::Month)] {
        let Some(limit) = spending::shared(&cx, span) else {
            continue;
        };
        let (amount, rest) = spending::shortly(limit, &cx);
        let amount = Line::styled(amount, theme.style(Role::Text));
        // A large amount leaves no room for the long name.
        let short = if name == "24 hours" { "24 h" } else { name };
        let fits = text::width(name) + 1 + amount.width() <= width;
        let name = Line::styled(if fits { name } else { short }, theme.style(Role::Dim));
        lines.push(text::ends(name, amount, width));
        let parts = spending::parts_of(limit);
        lines.extend(parts.map(|parts| bar(parts, width, theme)));
        let at_right = |words: String, role| {
            text::ends(
                Line::default(),
                Line::styled(words, theme.style(role)),
                width,
            )
        };
        lines.push(at_right(rest, Role::Dim));
        if let Some((says, role)) = parts.and_then(Parts::warning) {
            lines.push(at_right(format!("▲ {says}"), role));
        }
    }
    let now = Line::styled("Now", theme.style(Role::Dim));
    // The words "at least" have no room here either.
    let sign = if cx.snapshot.spending.open_at_least {
        "≥ "
    } else {
        ""
    };
    let price = format!("{sign}{}", words::price(cx.snapshot.spending.per_hour));
    let price = Line::styled(price, theme.style(Role::Text));
    lines.push(text::ends(now, price, width));
    lines
}
