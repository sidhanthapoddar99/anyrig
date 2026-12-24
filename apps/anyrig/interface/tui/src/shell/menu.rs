//! The menu at the left: the sections in their groups, a sign where one needs a look, and what is spent
//! at its foot.

mod foot;
mod room;

use anyrig_pages::{SECTIONS, State};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    text::{Line, Span},
};

use self::room::Room;
use super::{clear, put_all};
use crate::{
    app::App,
    text,
    theme::{Role, Theme},
};

/// Inside the box.
fn inner(area: Rect) -> Rect {
    Rect::new(area.x + 1, area.y + 1, area.width - 2, area.height - 2)
}

/// Each section with its row on the screen.
pub(super) fn places(app: &App) -> Vec<(usize, Rect)> {
    let layout = app.shown.layout;
    let inner = inner(layout.menu);
    let room = Room::of(usize::from(inner.height));
    let rows = room
        .rows(layout.is_slim)
        .into_iter()
        .zip(inner.y..inner.bottom());
    rows.filter_map(|(row, y)| match row {
        room::Row::Section(at) => Some((at, Rect::new(inner.x, y, inner.width, 1))),
        _ => None,
    })
    .collect()
}

pub(super) fn draw(app: &App, buf: &mut Buffer) {
    let theme = app.theme();
    let layout = app.shown.layout;
    let (area, inner) = (layout.menu, inner(layout.menu));
    let room = Room::of(usize::from(inner.height));
    let width = usize::from(inner.width);
    let mut lines: Vec<Line<'static>> = room
        .rows(layout.is_slim)
        .into_iter()
        .map(|row| match row {
            room::Row::Gap => Line::default(),
            room::Row::Heading(words) => Line::styled(format!(" {words}"), theme.style(Role::Dim)),
            room::Row::Section(at) => section(app, at, width),
        })
        .collect();
    if room.has_foot && !layout.is_slim {
        let foot = foot::lines(app, width.saturating_sub(2));
        lines.resize(usize::from(inner.height) - foot.len(), Line::default());
        let padded = foot.into_iter().map(|line| {
            let mut spans = vec![Span::raw(" ")];
            spans.extend(text::spans(line));
            Line::from(spans)
        });
        lines.extend(padded);
    }
    lines.resize(usize::from(inner.height), Line::default());
    if layout.is_over {
        // With one free column, so that the page below does not touch it.
        let its = Rect::new(area.x, area.y, area.width + 1, area.height);
        clear(buf, its, theme);
    }
    put_all(buf, area, &framed(lines, width, theme));
    if app.in_menu
        && let Some((_, row)) = places(app).into_iter().find(|(at, _)| *at == app.section)
    {
        buf.set_style(row.intersection(buf.area), theme.selected());
    }
}

/// The menu's box has no room at the sides, so that a raised row fills it.
fn framed(lines: Vec<Line<'static>>, width: usize, theme: Theme) -> Vec<Line<'static>> {
    let edge = theme.style(Role::Faint);
    let rule = "─".repeat(width);
    let mut out = vec![Line::styled(format!("╭{rule}╮"), edge)];
    out.extend(lines.into_iter().map(|line| {
        let mut spans = vec![Span::styled("│", edge)];
        spans.extend(text::fit(line, width).spans);
        spans.push(Span::styled("│", edge));
        Line::from(spans)
    }));
    out.push(Line::styled(format!("╰{rule}╯"), edge));
    out
}

fn section(app: &App, at: usize, width: usize) -> Line<'static> {
    let theme = app.theme();
    let section = &SECTIONS[at];
    let is_open = at == app.section;
    let is_planned = section
        .pages
        .iter()
        .all(|page| matches!(page.state, State::Planned(_)));
    let name = match (is_open, is_planned) {
        (true, _) => theme.bold(),
        (false, true) => theme.style(Role::Dim),
        (false, false) => theme.style(Role::Text),
    };
    let mark = Span::styled(if is_open { "▌" } else { " " }, theme.style(Role::Accent));
    let key = section.key.to_string();
    let mut right = badge(app, section.id)
        .map(|(words, role)| Span::styled(words, theme.style(role)))
        .into_iter()
        .collect::<Vec<_>>();
    if app.shown.layout.is_slim {
        right.push(Span::raw(" "));
        let left = Line::from(vec![mark, Span::styled(key, name)]);
        return text::ends(left, Line::from(right), width);
    }
    if !right.is_empty() {
        right.push(Span::raw(" "));
    }
    right.push(Span::styled(format!("{key} "), theme.style(Role::Dim)));
    let left = Line::from(vec![mark, Span::styled(section.title, name)]);
    text::ends(left, Line::from(right), width)
}

/// Only what a person should know: servers that may cost money, problems, and a newer version.
fn badge(app: &App, section: &str) -> Option<(String, Role)> {
    let snapshot = app.snapshot.as_ref()?;
    let (sign, count, role) = match section {
        "servers" => {
            let open = snapshot.servers.iter().filter(|server| server.open);
            ("●", open.count(), Role::Good)
        }
        "health" => ("▲", snapshot.problems.len(), Role::Bad),
        "nodes" if snapshot.computer.newer.is_some() => {
            return Some(("↑".to_owned(), Role::Info));
        }
        _ => return None,
    };
    match count {
        0 => None,
        1..=99 => Some((format!("{sign}{count}"), role)),
        _ => Some((format!("{sign}99+"), role)),
    }
}
