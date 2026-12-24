//! Finding and sorting the rows of a table.

use std::cmp::Ordering;

use super::table::{By, Entry, Table};

impl Table {
    /// Keeps the rows that hold every word of `find`, and puts them in the order of one column. `sort` is
    /// the column and whether the order is turned round.
    pub(crate) fn arranged(mut self, find: &str, sort: Option<(usize, bool)>) -> Self {
        let words: Vec<String> = find.split_whitespace().map(str::to_lowercase).collect();
        self.all = self.entries.len();
        self.sorts = true;
        if !words.is_empty() {
            self.entries.retain(|entry| holds(entry, &words));
            self.only = find.trim().to_owned();
        }
        if let Some((column, turned)) = sort.filter(|(at, _)| *at < self.columns.len()) {
            // A stable sort, so rows that are equal keep the order the page gave them.
            self.entries
                .sort_by(|a, b| order(&a.cells[column].by, &b.cells[column].by, turned));
            self.sorted = Some((column, turned));
        }
        self
    }
}

fn holds(entry: &Entry, words: &[String]) -> bool {
    let mut all = entry.also.to_lowercase();
    for cell in &entry.cells {
        all.push('\n');
        all.push_str(&cell.text.to_lowercase());
    }
    words.iter().all(|word| all.contains(word.as_str()))
}

/// What is not known stands last, whichever way the order goes.
fn order(a: &By, b: &By, turned: bool) -> Ordering {
    let known = match (a, b) {
        (By::Nothing, By::Nothing) => return Ordering::Equal,
        (By::Nothing, _) => return Ordering::Greater,
        (_, By::Nothing) => return Ordering::Less,
        (By::Number(a), By::Number(b)) => b.cmp(a),
        (By::Words(a), By::Words(b)) => a.cmp(b),
        (By::Number(_), By::Words(_)) => Ordering::Less,
        (By::Words(_), By::Number(_)) => Ordering::Greater,
    };
    if turned { known.reverse() } else { known }
}
