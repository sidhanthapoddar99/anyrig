//! What the mouse can find on the screen, and where. The places are those of the drawing.

use ratatui::layout::{Position, Rect};

use super::{dialog, footer, menu, page};
use crate::{
    app::{App, keys::Act, level},
    widgets,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum On {
    Section(usize),
    Tab(usize),
    /// The ID of a row.
    Row(String),
    /// The head of a column.
    Head(usize),
    /// A key in the footer.
    Act(Act),
    /// A word in the list of a dialog.
    Choice(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Spot {
    pub(crate) area: Rect,
    pub(crate) on: On,
}

pub(crate) fn at(app: &App, (x, y): (u16, u16)) -> Option<Spot> {
    let at = Position { x, y };
    all(app).into_iter().find(|spot| spot.area.contains(at))
}

/// The part of a place on the page that no open menu covers.
pub(super) fn uncovered(app: &App, area: Rect) -> Rect {
    let layout = app.shown.layout;
    if !layout.is_over {
        return area;
    }
    let from = area.x.max(layout.menu.right() + 1);
    let width = area.right().saturating_sub(from);
    Rect::new(from, area.y, width, area.height)
}

fn all(app: &App) -> Vec<Spot> {
    if app.shown.layout.is_small {
        return Vec::new();
    }
    let keys = footer::places(app).into_iter();
    let mut spots: Vec<_> = keys
        .filter_map(|(key, area)| Some((key.act()?, area)))
        .map(|(act, area)| Spot {
            area,
            on: On::Act(act),
        })
        .collect();
    if app.dialog.is_some() {
        // A box over the page has everything that can be clicked, besides the keys.
        let choices = dialog::choices(app).into_iter();
        spots.extend(choices.map(|(at, area)| Spot {
            area,
            on: On::Choice(at),
        }));
        return spots;
    }
    let sections = menu::places(app).into_iter();
    spots.extend(sections.map(|(at, area)| Spot {
        area,
        on: On::Section(at),
    }));
    if let Some(area) = app.shown.layout.tabs {
        let tabs = page::tabs_of(app, uncovered(app, area)).shown.into_iter();
        spots.extend(tabs.map(|(at, _, area)| Spot {
            area,
            on: On::Tab(at),
        }));
    }
    spots.extend(rows(app).into_iter().map(|spot| Spot {
        area: uncovered(app, spot.area),
        ..spot
    }));
    spots
}

/// The rows and heads of the page that are in sight.
pub(super) fn rows(app: &App) -> Vec<Spot> {
    let area = app.shown.layout.body;
    let sheet = &app.shown.main;
    let top = app.level().map_or(0, |level| level.top);
    let lines = level::shown(sheet, top, usize::from(area.height));
    let mut spots = Vec::new();
    for (y, line) in (area.y..area.bottom()).zip(lines) {
        let its = sheet.marks.iter().filter(|mark| mark.line == line);
        spots.extend(its.map(|mark| Spot {
            area: Rect::new(
                area.x + u16::try_from(mark.x).unwrap_or(0),
                y,
                u16::try_from(mark.width).unwrap_or(0),
                1,
            ),
            on: match &mark.on {
                widgets::On::Row(id) => On::Row(id.clone()),
                widgets::On::Head(at) => On::Head(*at),
            },
        }));
    }
    spots
}
