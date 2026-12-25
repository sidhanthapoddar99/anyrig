//! A table. When the window is narrow it gives up the columns that matter least and says how many.

use anyrig_types::words;
use ratatui::text::{Line, Span};

use super::{Mark, On, Sheet, framed};
use crate::{
    text,
    theme::{Role, Theme},
};

const GAP: usize = 2;
const WIDEST_GAP: usize = 6;

pub(crate) struct Table {
    pub(crate) title: String,
    pub(crate) note: String,
    pub(crate) locked: bool,
    pub(crate) columns: Vec<Column>,
    pub(crate) entries: Vec<Entry>,
    /// What stands there when there is no row at all.
    pub(crate) empty: String,
    /// How many rows there were before the search, what was searched, and the order.
    pub(super) all: usize,
    pub(super) only: String,
    /// The words of the search in small letters.
    pub(super) words: Vec<String>,
    pub(super) sorted: Option<(usize, bool)>,
    /// Whether a click on a head sorts.
    pub(super) sorts: bool,
    /// Whether the keys pass its rows by, because there is nothing more to say about one.
    still: bool,
}

pub(crate) struct Column {
    pub(crate) head: &'static str,
    pub(crate) right: bool,
    /// Longer words are cut to this when there is little room, and to `most` when there is enough.
    pub(crate) least: usize,
    pub(crate) most: usize,
    /// The highest one goes first when there is no room. 0 always stays.
    pub(crate) goes: u8,
}

impl Column {
    pub(crate) const fn new(head: &'static str, least: usize, most: usize, goes: u8) -> Self {
        Self {
            head,
            right: false,
            least,
            most,
            goes,
        }
    }

    pub(crate) const fn right(mut self) -> Self {
        self.right = true;
        self
    }
}

pub(crate) struct Entry {
    pub(crate) id: String,
    pub(crate) cells: Vec<Cell>,
    /// What a search finds and the table never shows, each with its name.
    pub(crate) also: Vec<(&'static str, String)>,
}

pub(crate) struct Cell {
    pub(crate) text: String,
    pub(crate) role: Role,
    pub(crate) by: By,
}

/// What a cell is sorted by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum By {
    Words(String),
    /// The highest first.
    Number(i128),
    /// It is not known.
    Nothing,
}

impl Cell {
    pub(crate) fn words(words: &str, role: Role) -> Self {
        Self {
            text: words::clean(words),
            role,
            by: By::Words(words.to_lowercase()),
        }
    }

    pub(crate) fn number(words: String, number: impl Into<i128>, role: Role) -> Self {
        Self {
            text: words,
            role,
            by: By::Number(number.into()),
        }
    }

    /// Something that is not known or does not exist, in a word that says which.
    pub(crate) fn missing(words: &str) -> Self {
        Self {
            text: words::clean(words),
            role: Role::Dim,
            by: By::Nothing,
        }
    }
}

impl Table {
    pub(crate) fn new(title: impl Into<String>, columns: Vec<Column>, empty: &str) -> Self {
        Self {
            title: title.into(),
            note: String::new(),
            locked: false,
            columns,
            entries: Vec::new(),
            empty: empty.to_owned(),
            all: 0,
            only: String::new(),
            words: Vec::new(),
            sorted: None,
            sorts: false,
            still: false,
        }
    }

    pub(crate) fn still(mut self) -> Self {
        self.still = true;
        self
    }

    pub(crate) fn note(mut self, note: String) -> Self {
        self.note = note;
        self
    }

    pub(crate) fn entries(mut self, entries: Vec<Entry>) -> Self {
        self.all = entries.len();
        self.entries = entries;
        self
    }

    pub(super) fn sheet(&self, width: usize, theme: Theme) -> Sheet {
        let room = width.saturating_sub(4);
        let (shown, gap) = self.fitted(room);
        let mut marks = Vec::new();
        let mut lines = vec![self.head(&shown, gap, theme, &mut marks)];
        for entry in &self.entries {
            if !self.still {
                marks.push(Mark {
                    line: lines.len() + 1,
                    x: 1,
                    width: width.saturating_sub(2),
                    on: On::Row(entry.id.clone()),
                });
            }
            lines.push(self.row(entry, &shown, gap, theme));
            if let Some(why) = self.out_of_sight(entry, &shown) {
                let line = format!("  └ {why}");
                lines.push(Line::styled(line, theme.style(Role::Dim)));
            }
        }
        if self.entries.is_empty() {
            let words = if self.all > 0 && !self.words.is_empty() {
                format!("Nothing here holds “{}”.", self.only)
            } else {
                self.empty.clone()
            };
            let lines_of = text::wrap(&words, room).into_iter();
            lines.extend(lines_of.map(|line| Line::styled(line, theme.style(Role::Dim))));
        }
        let last = lines.len();
        let title = if self.locked {
            theme.style(Role::Dim)
        } else {
            theme.bold()
        };
        let hidden = self.columns.len() - shown.len();
        Sheet {
            lines: framed(&self.title, &self.says(hidden), title, lines, width, theme),
            marks,
            sticky: vec![(1, last)],
            columns: if self.sorts {
                shown.iter().map(|(at, _)| *at).collect()
            } else {
                Vec::new()
            },
        }
    }

    /// What stands at the right of the title: the search, the order, and what has no room.
    fn says(&self, hidden: usize) -> String {
        let mut says = Vec::new();
        if hidden > 0 {
            says.push(format!(
                "{} hidden",
                anyrig_types::words::count(hidden, "column")
            ));
        }
        if !self.only.is_empty() {
            let (some, all) = (self.entries.len(), self.all);
            says.push(format!("“{}” in {some} of {all}", self.only));
        }
        if let Some((column, turned)) = self.sorted {
            let sign = if turned { "↑" } else { "↓" };
            let head = self.columns[column].head;
            says.push(format!("by {} {sign}", head.to_lowercase()));
        }
        if !self.note.is_empty() {
            says.push(self.note.clone());
        }
        says.join(" · ")
    }

    /// The columns that fit, each with its width, and the room between two of them.
    fn fitted(&self, room: usize) -> (Vec<(usize, usize)>, usize) {
        let wanted: Vec<usize> = (0..self.columns.len()).map(|at| self.wants(at)).collect();
        let mut shown: Vec<usize> = (0..self.columns.len()).collect();
        let least = |at: usize| {
            let column = &self.columns[at];
            // A head is never cut, and a column whose words are short needs no more than they do.
            column
                .least
                .max(text::width(column.head) + 1)
                .min(wanted[at])
        };
        loop {
            let needs = shown.iter().map(|at| least(*at)).sum::<usize>()
                + GAP * shown.len().saturating_sub(1);
            let gone = shown
                .iter()
                .enumerate()
                .filter(|(_, at)| self.columns[**at].goes > 0)
                .max_by_key(|(_, at)| self.columns[**at].goes)
                .map(|(place, _)| place);
            match gone {
                Some(place) if needs > room => shown.remove(place),
                _ => break,
            };
        }
        let mut free = room.saturating_sub(GAP * shown.len().saturating_sub(1));
        let mut widths: Vec<(usize, usize)> = shown.iter().map(|at| (*at, least(*at))).collect();
        free = free.saturating_sub(widths.iter().map(|(_, wide)| wide).sum());
        // The room that is left goes round one cell at a time, so no column takes it all.
        while free > 0 {
            let before = free;
            for (at, wide) in &mut widths {
                if free > 0 && *wide < wanted[*at] {
                    *wide += 1;
                    free -= 1;
                }
            }
            if free == before {
                break;
            }
        }
        let gaps = widths.len().saturating_sub(1).max(1);
        (widths, (GAP + free / gaps).min(WIDEST_GAP))
    }

    fn wants(&self, at: usize) -> usize {
        let column = &self.columns[at];
        // One more for the sign of the order.
        let head = text::width(column.head) + 1;
        self.entries
            .iter()
            .map(|entry| text::width(&entry.cells[at].text))
            .max()
            .unwrap_or(0)
            .min(column.most)
            .max(head)
    }

    fn head(
        &self,
        shown: &[(usize, usize)],
        gap: usize,
        theme: Theme,
        marks: &mut Vec<Mark>,
    ) -> Line<'static> {
        let mut x = 0;
        let cells = shown.iter().map(|(at, wide)| {
            let column = &self.columns[*at];
            let sign = match self.sorted {
                Some((by, turned)) if by == *at => {
                    if turned {
                        "↑"
                    } else {
                        "↓"
                    }
                }
                _ => "",
            };
            if self.sorts {
                marks.push(Mark {
                    line: 1,
                    x: x + 2,
                    width: *wide,
                    on: On::Head(*at),
                });
            }
            x += wide + gap;
            let words = format!("{}{sign}", column.head.to_uppercase());
            placed(&words, theme.style(Role::Dim), column.right, *wide)
        });
        joined(cells, gap)
    }

    fn row(
        &self,
        entry: &Entry,
        shown: &[(usize, usize)],
        gap: usize,
        theme: Theme,
    ) -> Line<'static> {
        let cells = shown.iter().map(|(at, wide)| {
            let cell = &entry.cells[*at];
            placed(
                &cell.text,
                theme.style(cell.role),
                self.columns[*at].right,
                *wide,
            )
        });
        joined(cells, gap)
    }
}

fn placed(words: &str, style: ratatui::style::Style, right: bool, wide: usize) -> Span<'static> {
    let words = text::clip(words, wide);
    let fill = " ".repeat(wide.saturating_sub(text::width(&words)));
    let words = if right {
        format!("{fill}{words}")
    } else {
        format!("{words}{fill}")
    };
    Span::styled(words, style)
}

fn joined(cells: impl Iterator<Item = Span<'static>>, gap: usize) -> Line<'static> {
    let mut spans = Vec::new();
    for cell in cells {
        if !spans.is_empty() {
            spans.push(Span::raw(" ".repeat(gap)));
        }
        spans.push(cell);
    }
    Line::from(spans)
}
