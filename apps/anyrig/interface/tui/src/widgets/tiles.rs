//! Small boxes in a row, each with one number that a person looks for first.

use ratatui::text::{Line, Span};

use super::{Sheet, framed};
use crate::theme::{Role, Theme};

/// A tile narrower than this cannot hold an amount beside its cap.
const LEAST: usize = 24;

pub(crate) struct Tile {
    pub(crate) title: &'static str,
    pub(crate) first: Line<'static>,
    pub(crate) second: Second,
}

pub(crate) enum Second {
    Words(Line<'static>),
    /// How much of a whole is used, in thousandths.
    Bar(u16),
}

impl Tile {
    pub(crate) fn words(title: &'static str, first: Line<'static>, second: Line<'static>) -> Self {
        Self {
            title,
            first,
            second: Second::Words(second),
        }
    }

    fn lines(&self, width: usize, theme: Theme) -> Vec<Line<'static>> {
        let second = match &self.second {
            Second::Words(line) => line.clone(),
            Second::Bar(share) => bar(*share, width.saturating_sub(4), theme),
        };
        let lines = vec![self.first.clone(), second];
        framed(
            self.title,
            "",
            theme.style(Role::Dim),
            lines,
            width,
            theme,
        )
    }
}

pub(super) fn sheet(tiles: &[Tile], width: usize, theme: Theme) -> Sheet {
    if tiles.is_empty() {
        return Sheet::default();
    }
    let gaps = tiles.len() - 1;
    let across = if width >= tiles.len() * LEAST + gaps {
        tiles.len()
    } else {
        2
    };
    let mut out = Sheet::default();
    for row in tiles.chunks(across) {
        let each = (width - (across - 1)) / across;
        let mut line = Sheet::default();
        let mut used = 0;
        for (at, tile) in row.iter().enumerate() {
            // The last one takes what the division left over.
            let its = if at + 1 == across { width - used } else { each };
            let lines = Sheet {
                lines: tile.lines(its, theme),
                ..Sheet::default()
            };
            line = if at == 0 {
                lines
            } else {
                line.beside(lines, used - 1)
            };
            used += its + 1;
        }
        out.below(line);
    }
    out
}

/// A thin bar. Its colour says how near the end is, and the numbers beside it say the same.
pub(crate) fn bar(thousandths: u16, width: usize, theme: Theme) -> Line<'static> {
    let role = match thousandths {
        0..750 => Role::Bar,
        750..1000 => Role::Warn,
        _ => Role::Bad,
    };
    let halves = (usize::from(thousandths.min(1000)) * width * 2).div_ceil(1000);
    let (full, half) = (halves / 2, halves % 2);
    let mut spans = vec![Span::styled("━".repeat(full), theme.style(role))];
    if half == 1 {
        spans.push(Span::styled("╸", theme.style(role)));
    }
    spans.push(Span::styled(
        "─".repeat(width - full - half),
        theme.style(Role::Faint),
    ));
    Line::from(spans)
}
