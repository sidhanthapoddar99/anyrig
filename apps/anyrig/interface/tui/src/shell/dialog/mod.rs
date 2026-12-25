//! The box over the page: a value to type or to choose, a question, or a refusal.

mod kept;
mod setting;
mod work;

use ratatui::{buffer::Buffer, layout::Rect};

use super::{clear, put_all};
use crate::{
    app::{
        App,
        edit::{Dialog, Stage},
    },
    pages::refused,
    widgets::{Block, Boxed, Sheet},
};

const WIDTH: u16 = 62;

/// The part of a list that a box shows.
#[derive(Clone, Copy, Debug)]
struct List {
    /// The line inside the box where it begins.
    line: usize,
    /// The first value in sight, and how many of them there are.
    first: usize,
    count: usize,
    /// The one that is chosen.
    at: Option<usize>,
}

pub(super) fn draw(app: &App, buf: &mut Buffer) {
    let Some((sheet, list, area)) = place(app) else {
        return;
    };
    let theme = app.theme();
    clear(buf, area, theme);
    put_all(buf, area, &sheet.lines);
    let at = list.and_then(|list| list.at);
    let row = choices(app)
        .into_iter()
        .find(|(choice, _)| Some(*choice) == at);
    if let Some((_, row)) = row {
        buf.set_style(row.intersection(buf.area), theme.selected());
    }
}

/// The lines of the box, its list, and where it stands: in the middle.
fn place(app: &App) -> Option<(Sheet, Option<List>, Rect)> {
    let theme = app.theme();
    let (title, items, list) = match app.dialog.as_ref()? {
        Dialog::Notice(refusal) => ("This was refused".to_owned(), refused(refusal), None),
        Dialog::Edit(edit) => {
            let (items, list) = setting::lines(edit, app.limits(), theme);
            (edit.field.title.to_owned(), items, list)
        }
        Dialog::Choose(choose) => {
            let (items, list) = work::choose(choose, theme);
            (choose.field.title().to_owned(), items, Some(list))
        }
        Dialog::Sure(sure) => (sure.quote.asks.clone(), work::sure(sure), None),
        Dialog::Longer(longer) => {
            let title = format!("Let {} run longer", longer.name);
            (title, work::longer(longer, app.limits(), theme), None)
        }
        Dialog::Ending(ending) => {
            let title = match ending.ids.len() {
                1 => "End this server".to_owned(),
                several => format!("End {several} servers"),
            };
            (title, work::ending(ending, theme), None)
        }
        Dialog::Kept(its) => (kept::title(its), kept::lines(its, theme), None),
        Dialog::Stop { title, .. } => ("Stop this start?".to_owned(), work::stop(title), None),
        Dialog::Pay(price) => ("Ask for the bills?".to_owned(), work::pay(*price), None),
        Dialog::Leave => (
            "Leave while this is at work?".to_owned(),
            work::leave(&app.desk.jobs),
            None,
        ),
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
    if matches!(&app.dialog, Some(Dialog::Edit(edit)) if edit.stage != Stage::Open) {
        return Vec::new();
    }
    let Some((_, Some(list), area)) = place(app) else {
        return Vec::new();
    };
    // The box's own first line stands above.
    let first = area.y + 1 + u16::try_from(list.line).unwrap_or(0);
    (first..area.bottom().saturating_sub(1))
        .enumerate()
        .take(list.count)
        .map(|(at, y)| (list.first + at, Rect::new(area.x + 1, y, area.width - 2, 1)))
        .collect()
}

/// Whether a box is worth drawing. What is saved without a question needs none for the blink of an eye.
pub(super) fn is_drawn(app: &App) -> bool {
    use crate::app::edit::What;
    match &app.dialog {
        None => false,
        Some(Dialog::Edit(edit)) => {
            edit.stage != Stage::Saving || !matches!(edit.what, What::Set(_))
        }
        Some(_) => true,
    }
}
