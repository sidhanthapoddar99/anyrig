//! The foot of the menu: how much of the caps is used, and what an hour costs now.

use anyrig_inventory::view::Span;
use ratatui::text::Line;

use crate::{app::App, fmt, pages::spending, text, theme::Role, widgets::bar};

pub(super) const ROWS: usize = 7;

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
        let (_, cap) = spending::of_cap(limit, &cx);
        // The words "at least" have no room here.
        let sign = if limit.at_least { "≥ " } else { "" };
        let used = format!("{sign}{}", fmt::cost(limit.used));
        let name = Line::styled(name, theme.style(Role::Dim));
        let used = Line::styled(used, theme.style(Role::Text));
        lines.push(text::ends(name, used, width));
        lines.push(match spending::share_of(limit) {
            Some(share) => bar(share, width, theme),
            None => Line::default(),
        });
        let cap = Line::styled(cap, theme.style(Role::Dim));
        lines.push(text::ends(Line::default(), cap, width));
    }
    let now = Line::styled("Now", theme.style(Role::Dim));
    let price = fmt::price(cx.snapshot.spending.per_hour);
    let price = Line::styled(price, theme.style(Role::Text));
    lines.push(text::ends(now, price, width));
    lines
}
