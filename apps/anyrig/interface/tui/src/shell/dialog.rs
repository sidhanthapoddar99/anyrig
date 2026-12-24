//! The box over the page: a value to type or to choose, a question, or a refusal.

use anyrig_config::Kind;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    text::{Line, Span},
};
use serde_json::Value;

use super::put_all;
use crate::{
    app::{
        App,
        edit::{Dialog, Edit, Stage, What},
    },
    pages::{refused, settings::words},
    text,
    theme::{Role, Theme},
    widgets::{Block, Boxed, Item, Sheet},
};

const WIDTH: u16 = 62;

pub(super) fn draw(app: &App, buf: &mut Buffer) {
    let Some((sheet, _, area)) = place(app) else {
        return;
    };
    let theme = app.theme();
    let clear = area.intersection(buf.area);
    for y in clear.y..clear.bottom() {
        for x in clear.x..clear.right() {
            buf[(x, y)].reset();
        }
    }
    buf.set_style(clear, theme.base());
    put_all(buf, area, &sheet.lines);
    if let Some(Dialog::Edit(edit)) = &app.dialog
        && let What::Pick { at, .. } = &edit.what
        && let Some((_, row)) = choices(app).into_iter().find(|(choice, _)| choice == at)
    {
        buf.set_style(row.intersection(buf.area), theme.selected());
    }
}

/// The lines of the box, the line where its list begins, and where it stands: in the middle.
fn place(app: &App) -> Option<(Sheet, Option<usize>, Rect)> {
    let theme = app.theme();
    let (title, items, list) = match app.dialog.as_ref()? {
        Dialog::Notice(refusal) => ("This was refused", refused(refusal), None),
        Dialog::Edit(edit) => {
            let (items, list) = lines(edit, theme);
            (edit.field.title, items, list)
        }
    };
    let window = app.shown.layout;
    let width = WIDTH.min(window.header.width);
    let boxed = [Block::Boxed(Boxed::new(title, items))];
    let sheet = Sheet::of(&boxed, usize::from(width), theme);
    let most = window.message.y.saturating_sub(1);
    let height = u16::try_from(sheet.lines.len())
        .unwrap_or(u16::MAX)
        .min(most);
    let x = (window.header.width - width) / 2;
    let y = 1 + (most - height) / 2;
    Some((sheet, list, Rect::new(x, y, width, height)))
}

/// The words that can be chosen, each with its row.
pub(super) fn choices(app: &App) -> Vec<(usize, Rect)> {
    let Some(Dialog::Edit(edit)) = &app.dialog else {
        return Vec::new();
    };
    let (What::Pick { options, .. }, Stage::Open) = (&edit.what, edit.stage) else {
        return Vec::new();
    };
    let Some((_, Some(from), area)) = place(app) else {
        return Vec::new();
    };
    let first = area.y + u16::try_from(from).unwrap_or(0);
    (first..area.bottom().saturating_sub(1))
        .enumerate()
        .take(options.len())
        .map(|(at, y)| (at, Rect::new(area.x + 1, y, area.width - 2, 1)))
        .collect()
}

fn lines(edit: &Edit, theme: Theme) -> (Vec<Item>, Option<usize>) {
    let mut items = Vec::new();
    let mut list = None;
    match (&edit.what, edit.stage) {
        (_, Stage::Asking) => {
            items.push(Item::Words(edit.question().unwrap_or_default(), Role::Text));
        }
        (What::Text(typed), _) => {
            let (before, after) = match edit.field.kind {
                Kind::Dollars => ("$ ", ""),
                _ => ("", " hours"),
            };
            let room = usize::from(WIDTH) - 14;
            let style = if edit.marked {
                theme.selected()
            } else {
                theme.bold()
            };
            items.push(Item::Line(Line::from(vec![
                Span::styled(before, theme.style(Role::Dim)),
                Span::styled(text::tail(typed, room), style),
                Span::styled("▏", theme.style(Role::Accent)),
                Span::styled(after, theme.style(Role::Dim)),
            ])));
            items.push(Item::Gap);
            items.push(Item::Words(takes(edit), Role::Dim));
        }
        (What::Pick { options, .. }, _) => {
            // The box's own first line stands above.
            list = Some(1);
            items.extend(options.iter().map(|option| {
                let sign = if *option == edit.old { "●" } else { "○" };
                let words = option_words(edit.field.kind, option);
                Item::Line(Line::styled(
                    format!("{sign} {words}"),
                    theme.style(Role::Text),
                ))
            }));
        }
        (What::Set(_), _) => {}
    }
    if edit.stage == Stage::Saving {
        items.push(Item::Words("Saving…".to_owned(), Role::Dim));
    }
    if let Some(refusal) = &edit.refusal {
        items.push(Item::Gap);
        items.extend(refused(refusal));
    }
    (items, list)
}

fn option_words(kind: Kind, option: &Value) -> String {
    match (kind, option) {
        (Kind::Account, Value::Null) => "none, so each start has to name one".to_owned(),
        _ => words(kind, option),
    }
}

/// What may be typed.
fn takes(edit: &Edit) -> String {
    match edit.field.kind {
        Kind::Dollars => "US dollars, such as 20 or 0.35. Leave it empty for no cap.".to_owned(),
        Kind::Hours { most } => {
            format!("A whole number from 1 to {most}. Leave it empty for anyrig's default.")
        }
        _ => String::new(),
    }
}
