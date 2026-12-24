//! A box with facts, sentences or settings in it.

use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::{Mark, On, Sheet, framed};
use crate::{
    text,
    theme::{Role, Theme},
};

/// The widest a label may be before its text begins.
const LABEL: usize = 16;
/// From this width on, what a row is for stands beside its name and not below it.
const BESIDE: usize = 84;
const NAME: usize = 26;
const MEANING: usize = 22;

pub(crate) struct Boxed {
    pub(crate) title: String,
    pub(crate) note: String,
    /// A box of a page that is not built yet is dim.
    pub(crate) locked: bool,
    pub(crate) items: Vec<Item>,
}

pub(crate) enum Item {
    /// A name and what it is.
    Fact(&'static str, String, Role),
    /// A key, a sign or a command, and what it does.
    Meaning(String, Role, &'static str),
    /// Sentences, wrapped.
    Words(String, Role),
    /// One point of a list.
    Point(String),
    /// A line as it is, cut when it is too long.
    Line(Line<'static>),
    Row(Row),
    Gap,
}

/// A name at the left and a value at the right.
pub(crate) struct Row {
    /// Its ID, when the keys can select it.
    pub(crate) id: Option<String>,
    pub(crate) name: String,
    pub(crate) what: &'static str,
    pub(crate) value: Line<'static>,
}

impl Boxed {
    pub(crate) fn new(title: impl Into<String>, items: Vec<Item>) -> Self {
        Self {
            title: title.into(),
            note: String::new(),
            locked: false,
            items,
        }
    }

    pub(crate) fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    pub(crate) fn locked(mut self) -> Self {
        self.locked = true;
        self
    }

    pub(super) fn sheet(&self, width: usize, theme: Theme) -> Sheet {
        let room = width.saturating_sub(4);
        let name = if self.locked {
            theme.style(Role::Dim)
        } else {
            theme.style(Role::Text)
        };
        let labels = self.items.iter().filter_map(|item| match item {
            Item::Fact(label, ..) => Some(text::width(label) + 2),
            _ => None,
        });
        let label_room = labels.max().unwrap_or(0).max(LABEL);
        let (mut lines, mut marks) = (Vec::new(), Vec::new());
        // All of them or none, because a box with both is hard to read.
        let is_beside = self.items.iter().all(|item| match item {
            Item::Row(row) => row.fits_beside(room),
            _ => true,
        });
        for item in &self.items {
            // The box's own first line stands above.
            let at = lines.len() + 1;
            match item {
                Item::Fact(label, words, role) => {
                    fact((label, label_room), words, *role, room, theme, &mut lines)
                }
                Item::Meaning(sign, role, words) => {
                    let first = format!("{sign:<MEANING$}");
                    let first = Span::styled(first, theme.style(*role));
                    hanging(first, words, theme.style(Role::Dim), room, &mut lines);
                }
                Item::Words(words, role) => lines.extend(
                    text::wrap(words, room)
                        .into_iter()
                        .map(|line| Line::styled(line, theme.style(*role))),
                ),
                Item::Point(words) => {
                    let first = Span::styled("· ", theme.style(Role::Dim));
                    hanging(first, words, name, room, &mut lines);
                }
                Item::Line(line) => lines.push(line.clone()),
                Item::Gap => lines.push(Line::default()),
                Item::Row(row) => {
                    row.lines(name, (room, is_beside), theme, &mut lines);
                    if let Some(id) = &row.id {
                        marks.push(Mark {
                            line: at,
                            x: 1,
                            width: width.saturating_sub(2),
                            on: On::Row(id.clone()),
                        });
                    }
                }
            }
        }
        let title = if self.locked { name } else { theme.bold() };
        Sheet {
            lines: framed(&self.title, &self.note, title, lines, width, theme),
            marks,
            sticky: Vec::new(),
            columns: Vec::new(),
        }
    }
}

fn fact(
    (label, label_room): (&str, usize),
    words: &str,
    role: Role,
    room: usize,
    theme: Theme,
    lines: &mut Vec<Line<'static>>,
) {
    let label = text::fit(Line::from(label.to_owned()), label_room);
    let label: String = label.spans.iter().map(|s| s.content.as_ref()).collect();
    let first = Span::styled(label, theme.style(Role::Dim));
    hanging(first, words, theme.style(role), room, lines);
}

/// The first line begins with `first`, and those below stand under the text.
fn hanging(
    first: Span<'static>,
    words: &str,
    style: Style,
    room: usize,
    lines: &mut Vec<Line<'static>>,
) {
    let by = first.width();
    let mut first = Some(first);
    for line in text::wrap(words, room.saturating_sub(by)) {
        let head = first.take().unwrap_or_else(|| Span::raw(" ".repeat(by)));
        lines.push(Line::from(vec![head, Span::styled(line, style)]));
    }
}

impl Row {
    fn fits_beside(&self, room: usize) -> bool {
        room >= BESIDE && NAME + text::width(self.what) + self.value.width() + 2 <= room
    }

    fn lines(
        &self,
        name: Style,
        (room, is_beside): (usize, bool),
        theme: Theme,
        lines: &mut Vec<Line<'static>>,
    ) {
        let dim = theme.style(Role::Dim);
        let title = Line::styled(self.name.clone(), name);
        if self.what.is_empty() {
            lines.push(text::ends(title, self.value.clone(), room));
            return;
        }
        if is_beside {
            let mut left = text::fit(title, NAME);
            left.spans.push(Span::styled(self.what, dim));
            lines.push(text::ends(left, self.value.clone(), room));
            return;
        }
        lines.push(text::ends(title, self.value.clone(), room));
        let what = text::wrap(self.what, room.saturating_sub(2));
        lines.extend(
            what.into_iter()
                .map(|line| Line::styled(format!("  {line}"), dim)),
        );
    }
}
