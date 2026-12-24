//! Draws the whole window from the state. It changes nothing.

mod dialog;
mod footer;
mod header;
pub(crate) mod layout;
mod menu;
mod page;
pub(crate) mod spots;

use ratatui::{buffer::Buffer, layout::Rect, text::Line};

use crate::{
    app::{App, edit::Dialog, edit::Stage, edit::What},
    shell::layout::LEAST,
    text,
    theme::Role,
};

pub(crate) fn draw(app: &App, buf: &mut Buffer) {
    let theme = app.theme();
    buf.set_style(buf.area, theme.base());
    if app.shown.layout.is_small {
        let words = format!(
            "anyrig needs a window of {} by {} or more. This one is {} by {}. q quits.",
            LEAST.0, LEAST.1, buf.area.width, buf.area.height
        );
        for (y, line) in (0..).zip(text::wrap(&words, usize::from(buf.area.width))) {
            put(
                buf,
                (0, y),
                &Line::styled(line, theme.style(Role::Text)),
                buf.area.width,
            );
        }
        return;
    }
    header::draw(app, buf);
    menu::draw(app, buf);
    page::draw(app, buf);
    footer::draw(app, buf);
    let has_a_box = match &app.dialog {
        None => false,
        Some(Dialog::Notice(_)) => true,
        // What is saved without a question needs no box for the blink of an eye.
        Some(Dialog::Edit(edit)) => {
            edit.stage != Stage::Saving || !matches!(edit.what, What::Set(_))
        }
    };
    if has_a_box {
        dialog::draw(app, buf);
    }
    if let Some(spot) = app.mouse_at.and_then(|at| spots::at(app, at)) {
        buf.set_style(spot.area.intersection(buf.area), theme.hovered());
    }
}

/// Writes a line where the window has room for it. The window can be smaller than the layout for the
/// moment between a change of its size and the message about it.
fn put(buf: &mut Buffer, (x, y): (u16, u16), line: &Line<'_>, width: u16) {
    let area = Rect::new(x, y, width, 1).intersection(buf.area);
    if area.height > 0 && area.width > 0 {
        buf.set_line(area.x, area.y, line, area.width);
    }
}

/// The lines of a box, below each other.
fn put_all(buf: &mut Buffer, area: Rect, lines: &[Line<'_>]) {
    for (y, line) in (area.y..area.bottom()).zip(lines) {
        put(buf, (area.x, y), line, area.width);
    }
}
