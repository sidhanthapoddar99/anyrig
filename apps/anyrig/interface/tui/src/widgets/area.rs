//! One number over time as a filled area, from the beginning at the left to the last moment at the right. A time
//! that nobody saw is hatched, so that it never looks like a zero.

use ratatui::text::{Line, Span};

use super::{Sheet, chart::EIGHTHS, framed};
use crate::{
    text,
    theme::{Role, Theme},
};

const HEIGHT: usize = 4;
/// What stands where nobody saw it.
pub(crate) const UNSEEN: &str = "░";

pub(crate) struct Area {
    pub(crate) title: &'static str,
    /// What the most is that there can be.
    pub(crate) note: String,
    /// The average and the highest.
    pub(crate) figures: String,
    /// The number at the top, and what stands beside the top and the foot.
    pub(crate) top: f64,
    pub(crate) labels: [String; 2],
    /// How long all of it is.
    pub(crate) long: String,
    /// The numbers for so many columns. Nothing where nobody saw it.
    pub(crate) columns: Box<dyn Fn(usize) -> Vec<Option<f64>>>,
}

impl Area {
    pub(super) fn sheet(&self, width: usize, theme: Theme) -> Sheet {
        let room = width.saturating_sub(4);
        let label = self.labels.iter().map(|it| text::width(it)).max();
        let label = label.unwrap_or(0);
        let wide = room.saturating_sub(label + 2);
        let numbers = (self.columns)(wide);
        let mut lines = vec![Line::styled(self.figures.clone(), theme.style(Role::Text))];
        for row in (0..HEIGHT).rev() {
            let name = match row {
                0 => self.labels[1].as_str(),
                r if r + 1 == HEIGHT => self.labels[0].as_str(),
                _ => "",
            };
            let mut spans = vec![
                Span::styled(format!("{name:>label$} "), theme.style(Role::Dim)),
                Span::styled("│", theme.style(Role::Faint)),
            ];
            for some in numbers.chunk_by(|one, next| one.is_some() == next.is_some()) {
                let (role, signs): (_, String) = match some[0] {
                    None => (Role::Faint, UNSEEN.repeat(some.len())),
                    Some(_) => {
                        let known = some.iter().flatten();
                        let signs = known.map(|one| EIGHTHS[eighths(*one, self.top, row)]);
                        (Role::Bar, signs.collect())
                    }
                };
                spans.push(Span::styled(signs, theme.style(role)));
            }
            lines.push(Line::from(spans));
        }
        let used = "0s".len() + text::width(&self.long) + 2;
        let line = "─".repeat(wide.saturating_sub(used));
        lines.push(Line::from(vec![
            Span::raw(" ".repeat(label + 2)),
            Span::styled("0s ", theme.style(Role::Dim)),
            Span::styled(line, theme.style(Role::Faint)),
            Span::styled(format!(" {}", self.long), theme.style(Role::Dim)),
        ]));
        Sheet {
            lines: framed(self.title, &self.note, theme.bold(), lines, width, theme),
            ..Sheet::default()
        }
    }
}

/// How much of the cell in this row, counted from the bottom, is filled. A number above nothing always shows.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "it is at most the eighths of a few rows"
)]
fn eighths(number: f64, top: f64, row: usize) -> usize {
    let all = (HEIGHT * 8) as f64;
    let filled = (number / top * all).ceil().clamp(0.0, all) as usize;
    filled.saturating_sub(row * 8).min(8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smallest_number_still_shows_and_the_highest_fills_its_column() {
        assert_eq!(eighths(0.01, 100.0, 0), 1);
        assert_eq!(eighths(0.0, 100.0, 0), 0);
        assert_eq!(eighths(100.0, 100.0, HEIGHT - 1), 8);
        assert_eq!(eighths(50.0, 100.0, HEIGHT / 2), 0);
        assert_eq!(eighths(50.0, 100.0, HEIGHT / 2 - 1), 8);
        // More than there can be, such as memory that was added meanwhile, stays in the chart.
        assert_eq!(eighths(500.0, 100.0, HEIGHT - 1), 8);
    }
}
