//! The last two lines: what was done or what is typed, and the keys that work now.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    text::{Line, Span},
};

use super::put;
use crate::{
    app::{
        App,
        keys::{self, Key},
    },
    text,
    theme::Role,
};

const GAP: usize = 3;

pub(super) fn draw(app: &App, buf: &mut Buffer) {
    let theme = app.theme();
    let layout = app.shown.layout;
    let line = if app.searching {
        let find = app.level().map_or("", |level| level.find.as_str());
        // The end of a long search is what the person types now.
        let room = usize::from(layout.message.width).saturating_sub(9);
        let tail = text::tail(find, room);
        Line::from(vec![
            Span::styled(" Find: ", theme.bold()),
            Span::styled(tail, theme.style(Role::Text)),
            Span::styled("▏", theme.style(Role::Accent)),
        ])
    } else if let Some((words, role)) = app.message() {
        let words = text::clip(&words, usize::from(layout.message.width).saturating_sub(2));
        Line::styled(format!(" {words}"), theme.style(role))
    } else {
        Line::default()
    };
    put(buf, (0, layout.message.y), &line, layout.message.width);
    for (key, area) in places(app) {
        let line = Line::from(vec![
            Span::styled(key.name.clone(), theme.style(Role::Accent)),
            Span::styled(format!(" {}", key.short), theme.style(Role::Dim)),
        ]);
        put(buf, (area.x, area.y), &line, area.width);
    }
}

/// The keys that fit, each with its place. Those that always stay stand at the end.
pub(super) fn places(app: &App) -> Vec<(&'static Key, Rect)> {
    let area = app.shown.layout.keys;
    let wide = |key: &Key| text::width(&key.name) + 1 + text::width(key.short);
    let (stay, mut some): (Vec<_>, Vec<_>) = keys::footer(app)
        .into_iter()
        .partition(|key| keys::stays(key));
    let mut room = usize::from(area.width).saturating_sub(2);
    room = room.saturating_sub(stay.iter().map(|key| wide(key) + GAP).sum());
    some.retain(|key| {
        let needs = wide(key) + GAP;
        let fits = needs <= room;
        // The first one that has no room ends the row, so the order says what matters.
        room = if fits { room - needs } else { 0 };
        fits
    });
    let mut x = area.x + 1;
    some.into_iter()
        .chain(stay)
        .map(|key| {
            let width = u16::try_from(wide(key)).unwrap_or(u16::MAX);
            let place = Rect::new(x, area.y, width, 1);
            x += width + u16::try_from(GAP).unwrap_or(0);
            (key, place)
        })
        .collect()
}
