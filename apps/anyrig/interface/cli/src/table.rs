//! Lists and facts as lines of text.

use anyrig_types::words::clean;
use unicode_width::UnicodeWidthStr;

/// A column: its head, and whether it is a number, which stands at the right.
pub(crate) type Column = (&'static str, bool);

/// The rows under their heads, each column as wide as its widest cell.
pub(crate) fn table<const N: usize>(columns: [Column; N], rows: &[[String; N]]) -> String {
    let rows: Vec<[String; N]> = rows
        .iter()
        .map(|row| std::array::from_fn(|at| clean(&row[at])))
        .collect();
    let head = columns.map(|(name, _)| name.to_owned());
    let widths: [usize; N] = std::array::from_fn(|at| {
        let all = std::iter::once(&head).chain(&rows);
        all.map(|row| row[at].width()).max().unwrap_or_default()
    });
    let mut text = String::new();
    for row in std::iter::once(&head).chain(&rows) {
        let mut line = String::new();
        for (at, cell) in row.iter().enumerate() {
            let fill = " ".repeat(widths[at] - cell.width());
            let (left, right) = if columns[at].1 {
                (fill, String::new())
            } else {
                (String::new(), fill)
            };
            line.push_str(&format!("{left}{cell}{right}  "));
        }
        text.push_str(line.trim_end());
        text.push('\n');
    }
    text
}

/// Each fact behind its name.
pub(crate) fn facts(facts: &[(&str, String)]) -> String {
    let width = facts.iter().map(|(name, _)| name.width()).max();
    let width = width.unwrap_or_default();
    let line = |(name, fact): &(&str, String)| format!("{name:width$}  {}\n", clean(fact));
    facts.iter().map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_is_as_wide_as_its_widest_cell() {
        let rows = [["東京", "$1.00"], ["loom\u{1b}", "$12.00"]].map(|row| row.map(str::to_owned));
        let text = table([("Name", false), ("Cost", true)], &rows);
        assert_eq!(text, "Name     Cost\n東京    $1.00\nloom   $12.00\n");
    }
}
