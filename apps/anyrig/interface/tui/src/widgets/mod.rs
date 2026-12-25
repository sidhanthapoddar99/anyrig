//! What a page is made of. A page says what stands in its blocks, and this module turns them into lines
//! of one width. The window then shows the part of those lines that fits.

mod area;
mod arrange;
mod boxed;
mod chart;
mod table;
mod tiles;

use ratatui::{
    style::Style,
    text::{Line, Span},
};

pub(crate) use self::{
    area::{Area, UNSEEN},
    boxed::{Boxed, FieldRow, Item, Row},
    chart::Chart,
    table::{By, Cell, Column, Entry, Table},
    tiles::{FREE, Parts, SET_ASIDE, Tile, USED, bar},
};
use crate::{
    text,
    theme::{Role, Theme},
};

/// Under this width two boxes stand one above the other.
const BESIDE: usize = 96;

pub(crate) enum Block {
    Tiles(Vec<Tile>),
    Table(Table),
    Boxed(Boxed),
    Chart(Chart),
    Area(Area),
    /// Beside each other when there is room.
    Pair(Box<[Self; 2]>),
}

/// What the mouse and the selection can find on a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum On {
    /// A row, by its own ID.
    Row(String),
    /// The head of a column that sorts.
    Head(usize),
}

#[derive(Clone, Debug)]
pub(crate) struct Mark {
    pub(crate) line: usize,
    pub(crate) x: usize,
    pub(crate) width: usize,
    pub(crate) on: On,
}

/// Blocks as lines, all of one width.
#[derive(Clone, Debug, Default)]
pub(crate) struct Sheet {
    pub(crate) lines: Vec<Line<'static>>,
    pub(crate) marks: Vec<Mark>,
    /// Lines that stay at the top while the lines up to the second number go by.
    pub(crate) sticky: Vec<(usize, usize)>,
    /// The columns in sight of the table that can be sorted. None when there is no such table.
    pub(crate) columns: Vec<usize>,
}

impl Sheet {
    pub(crate) fn of(blocks: &[Block], width: usize, theme: Theme) -> Self {
        let mut sheet = Self::default();
        for block in blocks {
            sheet.below(block.sheet(width, theme));
        }
        sheet
    }

    fn below(&mut self, other: Self) {
        let by = self.lines.len();
        self.lines.extend(other.lines);
        self.marks.extend(other.marks.into_iter().map(|mark| Mark {
            line: mark.line + by,
            ..mark
        }));
        self.columns.extend(other.columns);
        let sticky = other.sticky.into_iter();
        self.sticky
            .extend(sticky.map(|(from, to)| (from + by, to + by)));
    }

    /// Puts another one at the right, and makes the shorter one as tall as the other. Its heads no longer
    /// stay, because they fill only a part of a line.
    fn beside(mut self, mut other: Self) -> Self {
        let height = self.lines.len().max(other.lines.len());
        self.grow(height);
        other.grow(height);
        let by = self.lines.first().map_or(0, Line::width) + 1;
        for (line, right) in self.lines.iter_mut().zip(other.lines) {
            let mut spans = text::spans(std::mem::take(line));
            spans.push(Span::raw(" "));
            spans.extend(text::spans(right));
            *line = Line::from(spans);
        }
        self.marks.extend(other.marks.into_iter().map(|mark| Mark {
            x: mark.x + by,
            ..mark
        }));
        self.sticky.clear();
        self
    }

    /// Adds empty lines above the foot of its last box.
    fn grow(&mut self, height: usize) {
        let Some(foot) = self.lines.pop() else { return };
        let inside = foot.width().saturating_sub(2);
        let empty = Line::styled(format!("│{}│", " ".repeat(inside)), foot.style);
        while self.lines.len() + 1 < height {
            self.lines.push(empty.clone());
        }
        self.lines.push(foot);
    }

    /// The IDs of the rows, from the top.
    pub(crate) fn rows(&self) -> impl Iterator<Item = (&str, usize)> {
        self.marks.iter().filter_map(|mark| match &mark.on {
            On::Row(id) => Some((id.as_str(), mark.line)),
            On::Head(_) => None,
        })
    }
}

impl Block {
    fn sheet(&self, width: usize, theme: Theme) -> Sheet {
        match self {
            Self::Tiles(tiles) => tiles::sheet(tiles, width, theme),
            Self::Table(table) => table.sheet(width, theme),
            Self::Boxed(boxed) => boxed.sheet(width, theme),
            Self::Chart(chart) => chart.sheet(width, theme),
            Self::Area(area) => area.sheet(width, theme),
            Self::Pair(two) if width >= BESIDE => {
                let left = width / 2;
                let right = two[1].sheet(width - left - 1, theme);
                two[0].sheet(left, theme).beside(right)
            }
            Self::Pair(two) => Sheet::of(two.as_slice(), width, theme),
        }
    }
}

/// The head of a box, the lines inside it, and its foot.
fn framed(
    title: &str,
    note: &str,
    title_style: Style,
    lines: Vec<Line<'static>>,
    width: usize,
    theme: Theme,
) -> Vec<Line<'static>> {
    let edge = theme.style(Role::Faint);
    let inner = width.saturating_sub(4);
    let mut out = Vec::with_capacity(lines.len() + 2);
    out.push(top(title, note, title_style, width, theme));
    for line in lines {
        let mut spans = vec![Span::styled("│ ", edge)];
        spans.extend(text::fit(line, inner).spans);
        spans.push(Span::styled(" │", edge));
        out.push(Line::from(spans));
    }
    let foot = format!("╰{}╯", "─".repeat(width.saturating_sub(2)));
    out.push(Line::styled(foot, edge));
    out
}

fn top(title: &str, note: &str, style: Style, width: usize, theme: Theme) -> Line<'static> {
    let edge = theme.style(Role::Faint);
    let room = width.saturating_sub(6);
    // The title is what a person looks for, so the note gives way first.
    let title = text::clip(title, room);
    let note = text::clip(note, room.saturating_sub(text::width(&title) + 3));
    let mut spans = vec![Span::styled("╭", edge)];
    let mut used = 2;
    if !title.is_empty() {
        used += text::width(&title) + 2;
        spans.push(Span::styled(format!(" {title} "), style));
    }
    let tail = if note.is_empty() {
        0
    } else {
        text::width(&note) + 3
    };
    spans.push(Span::styled(
        "─".repeat(width.saturating_sub(used + tail)),
        edge,
    ));
    if !note.is_empty() {
        spans.push(Span::styled(format!(" {note} "), theme.style(Role::Dim)));
        spans.push(Span::styled("─", edge));
    }
    spans.push(Span::styled("╮", edge));
    Line::from(spans)
}
