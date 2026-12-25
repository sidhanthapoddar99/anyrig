//! Finding and sorting the rows of a table.

use anyrig_types::words;

use std::cmp::Ordering;

use super::table::{By, Entry, Table};
use crate::text;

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
            self.words = words;
        }
        if let Some((column, turned)) = sort.filter(|(at, _)| *at < self.columns.len()) {
            // A stable sort, so rows that are equal keep the order the page gave them.
            self.entries
                .sort_by(|a, b| order(&a.cells[column].by, &b.cells[column].by, turned));
            self.sorted = Some((column, turned));
        }
        self
    }

    /// The same for rows that the page itself has picked out of `all`, because the words are a need and no
    /// letters to look for.
    pub(crate) fn picked(self, find: &str, all: usize, sort: Option<(usize, bool)>) -> Self {
        let mut table = self.arranged("", sort);
        table.all = all;
        table.only = find.trim().to_owned();
        table
    }

    /// Why a search found this row, when a value that cannot be seen holds one of its words.
    pub(super) fn out_of_sight(&self, entry: &Entry, shown: &[(usize, usize)]) -> Option<String> {
        let holds = |value: &str, word: &String| value.to_lowercase().contains(word);
        let mut why: Vec<String> = Vec::new();
        for word in &self.words {
            let is_seen = shown
                .iter()
                .any(|(at, wide)| holds(&text::clip(&entry.cells[*at].text, *wide), word));
            if is_seen {
                continue;
            }
            let cells = self.columns.iter().zip(&entry.cells);
            let cells = cells.map(|(column, cell)| (column.head.to_lowercase(), &cell.text));
            let also = entry.also.iter();
            let also = also.map(|(name, value)| ((*name).to_owned(), value));
            let found = cells.chain(also).find(|(_, value)| holds(value, word));
            let words = found.map(|(name, value)| format!("{name}: {}", words::clean(value)));
            why.extend(words.filter(|words| !why.contains(words)));
        }
        (!why.is_empty()).then(|| why.join(" · "))
    }
}

fn holds(entry: &Entry, words: &[String]) -> bool {
    let cells = entry.cells.iter().map(|cell| cell.text.as_str());
    let also = entry.also.iter().map(|(_, value)| value.as_str());
    let all: Vec<String> = cells.chain(also).map(str::to_lowercase).collect();
    words
        .iter()
        .all(|word| all.iter().any(|value| value.contains(word)))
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
