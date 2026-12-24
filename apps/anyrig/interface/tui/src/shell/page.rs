//! The page: its title and question, the other pages of the section, and as much of it as fits.

use anyrig_pages::{State, phase};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    text::{Line, Span},
};

use super::{put, put_all, spots};
use crate::{
    app::{App, level},
    text,
    theme::Role,
    widgets::Sheet,
};

pub(super) fn draw(app: &App, buf: &mut Buffer) {
    let layout = app.shown.layout;
    title(app, buf, spots::uncovered(app, layout.title));
    if let Some(area) = layout.tabs {
        tabs(app, buf, spots::uncovered(app, area));
    }
    let (top, side_top) = app
        .level()
        .map_or((0, 0), |level| (level.top, level.side_top));
    window(app, buf, layout.body, &app.shown.main, top);
    if let Some(side) = layout.side {
        window(app, buf, side, &app.shown.side, side_top);
    }
    window(app, buf, layout.foot, &app.shown.foot, 0);
    selected(app, buf);
}

fn title(app: &App, buf: &mut Buffer, area: Rect) {
    let theme = app.theme();
    let page = app.page();
    let mut left = vec![Span::styled(page.title, theme.bold())];
    match &app.shown.crumb {
        Some(name) => {
            left.push(Span::styled(" › ", theme.style(Role::Dim)));
            left.push(Span::styled(name.clone(), theme.bold()));
        }
        None => left.push(Span::styled(
            format!("  {}", page.question),
            theme.style(Role::Dim),
        )),
    }
    let left = Line::from(left);
    let right = match page.state {
        State::Planned(plan) => {
            let words = format!("Phase {} · {}", plan.phase, phase(plan.phase));
            Line::styled(words, theme.style(Role::Dim))
        }
        State::Ready => Line::default(),
    };
    // The phase stands on the page too, so the question goes first when only one fits.
    let fits = left.width() + right.width() < usize::from(area.width);
    let right = if fits { right } else { Line::default() };
    let line = text::ends(left, right, usize::from(area.width));
    put(buf, (area.x, area.y), &line, area.width);
}

/// The names of the pages that fit around the open one, each with its place on the line, and how many
/// are out of sight at each end.
pub(super) struct Tabs {
    pub(super) shown: Vec<(usize, String, Rect)>,
    before: usize,
    after: usize,
}

const TAB_GAP: usize = 3;
/// `‹ 3 ` at the left, and as much at the right.
const MORE: usize = 5;

pub(super) fn tabs_of(app: &App, area: Rect) -> Tabs {
    let names: Vec<String> = app
        .section()
        .pages
        .iter()
        .map(|page| match page.state {
            State::Ready => page.title.to_owned(),
            State::Planned(_) => format!("{} ◇", page.title),
        })
        .collect();
    let wide = |from: usize, to: usize| {
        let names = names[from..to].iter().map(|name| text::width(name));
        names.sum::<usize>() + TAB_GAP * (to - from).saturating_sub(1)
    };
    let room = usize::from(area.width);
    let (mut from, mut to) = (0, names.len());
    let fits = |from: usize, to: usize| {
        let more = usize::from(from > 0) * MORE + usize::from(to < names.len()) * MORE;
        wide(from, to) + more <= room
    };
    // The open one stays, and the names furthest from it go first.
    while !fits(from, to) && to - from > 1 {
        if to - app.tab() > app.tab() - from {
            to -= 1;
        } else {
            from += 1;
        }
    }
    let mut x = usize::from(area.x) + if from > 0 { MORE } else { 0 };
    let shown = (from..to)
        .map(|at| {
            let width = text::width(&names[at]);
            let left = u16::try_from(x).unwrap_or(u16::MAX);
            x += width + TAB_GAP;
            let place = Rect::new(left, area.y, u16::try_from(width).unwrap_or(0), 1);
            (at, names[at].clone(), place)
        })
        .collect();
    Tabs {
        shown,
        before: from,
        after: names.len() - to,
    }
}

fn tabs(app: &App, buf: &mut Buffer, area: Rect) {
    let theme = app.theme();
    let tabs = tabs_of(app, area);
    let dim = theme.style(Role::Dim);
    if tabs.before > 0 {
        let more = Line::styled(format!("‹ {}", tabs.before), dim);
        put(buf, (area.x, area.y), &more, area.width);
    }
    for (at, name, place) in &tabs.shown {
        let is_planned = matches!(app.section().pages[*at].state, State::Planned(_));
        let style = if *at == app.tab() {
            theme
                .bold()
                .add_modifier(ratatui::style::Modifier::UNDERLINED)
        } else if is_planned {
            dim
        } else {
            theme.style(Role::Text)
        };
        put(
            buf,
            (place.x, place.y),
            &Line::styled(name.clone(), style),
            place.width,
        );
    }
    if tabs.after > 0 {
        let more = format!("{} ›", tabs.after);
        let x = area.right().saturating_sub(3);
        put(buf, (x, area.y), &Line::styled(more, dim), 3);
    }
}

/// The part of a sheet that shows, and in the last line how much more there is.
fn window(app: &App, buf: &mut Buffer, area: Rect, sheet: &Sheet, top: usize) {
    let height = usize::from(area.height);
    let all = sheet.lines.len();
    let shown = level::shown(sheet, top, height);
    let lines: Vec<_> = shown.iter().map(|at| sheet.lines[*at].clone()).collect();
    put_all(buf, area, &lines);
    if all > height && height > 0 {
        let below = all - (top + shown.len()).min(all);
        let mut words = Vec::new();
        if below > 0 {
            words.push(format!(
                "↓ {} below",
                anyrig_types::words::count(below, "line")
            ));
        }
        if top > 0 {
            words.push(format!("↑ {top} above"));
        }
        let line = Line::styled(
            format!(" {}", words.join(" · ")),
            app.theme().style(Role::Dim),
        );
        put(buf, (area.x, area.bottom() - 1), &line, area.width);
    }
}

/// The row that the keys act on: a mark, and a raised ground while the page has the keys.
fn selected(app: &App, buf: &mut Buffer) {
    let theme = app.theme();
    let selected = app.level().and_then(|level| level.selected.clone());
    let Some(id) = selected else { return };
    for spot in spots::rows(app) {
        if spot.on != spots::On::Row(id.clone()) {
            continue;
        }
        let mark = Line::styled("▌", theme.style(Role::Accent));
        put(buf, (spot.area.x, spot.area.y), &mark, 1);
        if !app.in_menu {
            buf.set_style(spot.area.intersection(buf.area), theme.selected());
        }
    }
}
