//! Cost per day as bars that stand beside each other, with the amounts at the left and the days below.

use anyrig_types::{money::Usd, words};
use ratatui::text::{Line, Span};

use super::{Sheet, framed};
use crate::{
    text,
    theme::{Role, Theme},
};

const HEIGHT: usize = 7;
pub(super) const EIGHTHS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

pub(crate) struct Chart {
    pub(crate) title: &'static str,
    pub(crate) note: String,
    /// The day in a few letters, and what it cost.
    pub(crate) days: Vec<(String, Usd)>,
}

impl Chart {
    pub(super) fn sheet(&self, width: usize, theme: Theme) -> Sheet {
        let room = width.saturating_sub(4);
        let most = self.days.iter().map(|(_, cost)| *cost).max();
        let top = scale(most.unwrap_or(Usd::ZERO));
        let labels = [
            words::cost(top),
            words::cost(Usd::from_micros(top.micros() / 2)),
            words::cost(Usd::ZERO),
        ];
        let label = labels.iter().map(|it| text::width(it)).max().unwrap_or(0);
        let days = self.days.len().max(1);
        // The columns that one day takes, and how many of them its bar fills.
        let step = (room.saturating_sub(label + 2) / days).clamp(1, 4);
        let thick = step.saturating_sub(1).max(1);
        let shown = days.min(room.saturating_sub(label + 2) / step);
        let shown = &self.days[self.days.len().saturating_sub(shown)..];
        let mut lines: Vec<_> = (0..HEIGHT)
            .rev()
            .map(|row| {
                let name = match row {
                    0 => &labels[2],
                    r if r + 1 == HEIGHT => &labels[0],
                    r if r == HEIGHT / 2 => &labels[1],
                    _ => "",
                };
                let bars = shown.iter().map(|(_, cost)| {
                    let one = EIGHTHS[eighths(*cost, top, row)].repeat(thick);
                    format!("{one}{}", " ".repeat(step - thick))
                });
                Line::from(vec![
                    Span::styled(format!("{name:>label$} "), theme.style(Role::Dim)),
                    Span::styled("│", theme.style(Role::Faint)),
                    Span::styled(bars.collect::<String>(), theme.style(Role::Bar)),
                ])
            })
            .collect();
        lines.push(Line::styled(
            format!("{} ╰{}", " ".repeat(label), "─".repeat(shown.len() * step)),
            theme.style(Role::Faint),
        ));
        lines.push(Line::styled(
            format!("{}{}", " ".repeat(label + 2), days_below(shown, step)),
            theme.style(Role::Dim),
        ));
        Sheet {
            lines: framed(self.title, &self.note, theme.bold(), lines, width, theme),
            ..Sheet::default()
        }
    }
}

/// How much of the cell in this row, counted from the bottom, a bar fills. A cost above nothing always
/// shows.
fn eighths(cost: Usd, top: Usd, row: usize) -> usize {
    let all = u128::from(cost.micros()) * (HEIGHT as u128) * 8;
    let filled = all.div_ceil(u128::from(top.micros()).max(1));
    usize::try_from(filled)
        .unwrap_or(usize::MAX)
        .saturating_sub(row * 8)
        .min(8)
}

/// The next round amount above the highest bar: 1, 2 or 5 with zeros behind it.
fn scale(most: Usd) -> Usd {
    let mut unit = 10_000_u64;
    loop {
        for step in [1, 2, 5] {
            let amount = unit.saturating_mul(step);
            if amount >= most.micros() || amount == u64::MAX {
                return Usd::from_micros(amount);
            }
        }
        unit = unit.saturating_mul(10);
    }
}

/// The names of some days under their bars, with room between them. The last day is always named.
fn days_below(days: &[(String, Usd)], step: usize) -> String {
    let wide = days.len() * step;
    let mut cells = vec![' '; wide];
    let mut free = wide;
    for (at, (name, _)) in days.iter().enumerate().rev() {
        let letters: Vec<char> = name.chars().collect();
        // Under the bar's start, and further left only at the right end, where it would not fit.
        let from = (at * step).min(wide.saturating_sub(letters.len()));
        let last = at + 1 == days.len();
        if from + letters.len() + usize::from(!last) * 3 > free || letters.len() > wide {
            continue;
        }
        cells[from..from + letters.len()].copy_from_slice(&letters);
        free = from;
    }
    cells.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_is_a_round_amount_that_no_bar_passes() {
        for (most, top) in [
            (0, 10_000),
            (12_300_000, 20_000_000),
            (50_000_000, 50_000_000),
        ] {
            assert_eq!(scale(Usd::from_micros(most)).micros(), top);
        }
        assert_eq!(scale(Usd::from_micros(u64::MAX)).micros(), u64::MAX);
    }

    #[test]
    fn the_smallest_cost_still_shows_and_the_highest_fills_its_column() {
        let top = Usd::from_micros(20_000_000);
        assert_eq!(eighths(Usd::from_micros(1), top, 0), 1);
        assert_eq!(eighths(Usd::ZERO, top, 0), 0);
        assert_eq!(eighths(top, top, HEIGHT - 1), 8);
    }

    #[test]
    fn the_last_day_is_always_named() {
        let days: Vec<_> = (1..=30)
            .map(|day| (format!("{day} Dec"), Usd::ZERO))
            .collect();
        for step in 1..=4 {
            let below = days_below(&days, step);
            assert!(below.ends_with("30 Dec"), "{below:?}");
            assert_eq!(below.chars().count(), 30 * step);
        }
    }
}
