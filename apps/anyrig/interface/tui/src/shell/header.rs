//! The first line: which anyrig this is, how fresh its numbers are, and what time it is.

use anyrig_types::words;
use ratatui::{
    buffer::Buffer,
    text::{Line, Span},
};

use super::put;
use crate::{app::App, text, theme::Role};

/// Numbers older than this many seconds are not fresh, because they are read every two.
const FRESH: i64 = 8;

pub(super) fn draw(app: &App, buf: &mut Buffer) {
    let theme = app.theme();
    let area = app.shown.layout.header;
    let mut left = vec![
        Span::styled(" ◆ ", theme.style(Role::Accent)),
        Span::styled("anyrig", theme.bold()),
    ];
    let times = app.times();
    let dim = theme.style(Role::Dim);
    let mut right = Vec::new();
    if let Some(snapshot) = &app.snapshot {
        let version = format!(" {}", words::clean(&snapshot.computer.version));
        left.push(Span::styled(version, dim));
        if let Some(newer) = &snapshot.computer.newer {
            let words = format!("  ↑ {}", words::clean(newer));
            left.push(Span::styled(words, theme.style(Role::Info)));
        }
        let age = app.now.duration_since(snapshot.read_at);
        right.push(if age.as_secs() <= FRESH {
            Span::styled("read just now", dim)
        } else {
            let words = format!("▲ read {} ago", words::span(age));
            Span::styled(words, theme.style(Role::Warn))
        });
        let name = text::clip(&words::clean(&snapshot.computer.name), 24);
        right.push(Span::styled(format!(" · {name}"), dim));
    } else if app.failure.is_some() {
        right.push(Span::styled("▲ cannot read", theme.style(Role::Bad)));
    } else {
        right.push(Span::styled("reading", dim));
    }
    let time = format!(" · {} · {} ", times.day(app.now), times.clock(app.now));
    right.push(Span::styled(time, dim));
    let line = text::ends(Line::from(left), Line::from(right), usize::from(area.width));
    put(buf, (area.x, area.y), &line, area.width);
}
