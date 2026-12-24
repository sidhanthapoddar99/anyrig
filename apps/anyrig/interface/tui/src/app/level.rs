//! Where a person is on one page: the selected row, how far it is scrolled, the search and the order.
//! An opened row is a level of its own above the page, so going back finds everything as it was.

use crate::widgets::Sheet;

#[derive(Clone, Debug, Default)]
pub(crate) struct Level {
    /// The ID of the row that is open here. Nothing for the page itself.
    pub(crate) item: Option<String>,
    /// The ID of the selected row.
    pub(crate) selected: Option<String>,
    /// Its place, to stay near it when it goes away.
    at: usize,
    /// The first line that shows.
    pub(crate) top: usize,
    pub(crate) side_top: usize,
    pub(crate) find: String,
    pub(crate) sort: Option<(usize, bool)>,
    /// Whether the selected row has to be in sight. The wheel looks around without moving it.
    follows: bool,
}

/// How many lines fit, and whether the last of them says how many do not.
pub(crate) fn room(lines: usize, height: usize) -> usize {
    if lines > height {
        height.saturating_sub(1)
    } else {
        height
    }
}

/// The lines of a sheet that show, from the top of the window. A table's head stays in sight.
pub(crate) fn shown(sheet: &Sheet, top: usize, height: usize) -> Vec<usize> {
    let room = room(sheet.lines.len(), height);
    let mut lines: Vec<usize> = (top..sheet.lines.len()).take(room).collect();
    if let (Some(first), Some(head)) = (lines.first_mut(), head_at(sheet, top)) {
        *first = head;
    }
    lines
}

/// The head that stays when the window begins at this line.
fn head_at(sheet: &Sheet, top: usize) -> Option<usize> {
    let mut heads = sheet.sticky.iter();
    heads
        .find(|(from, to)| *from < top && top < *to)
        .map(|(from, _)| *from)
}

impl Level {
    pub(crate) fn of(item: String) -> Self {
        Self {
            item: Some(item),
            ..Self::default()
        }
    }

    /// Selects a row. It comes into sight at the next [`Self::settle`].
    pub(crate) fn select(&mut self, id: String) {
        if self.selected.as_ref() != Some(&id) {
            self.side_top = 0;
        }
        self.selected = Some(id);
        self.follows = true;
    }

    /// Makes what is here fit what there is now.
    pub(crate) fn settle(&mut self, sheet: &Sheet, height: usize) {
        let rows: Vec<_> = sheet.rows().collect();
        let place = rows
            .iter()
            .position(|(id, _)| Some(*id) == self.selected.as_deref());
        let place = place.or_else(|| rows.len().checked_sub(1).map(|last| self.at.min(last)));
        match place {
            Some(at) => {
                if self.selected.is_none() {
                    // A page begins at its top, also when its first row stands further down.
                    self.selected = Some(rows[at].0.to_owned());
                } else if self.selected.as_deref() != Some(rows[at].0) {
                    self.select(rows[at].0.to_owned());
                }
                self.at = at;
                if self.follows {
                    self.bring_into_sight(sheet, rows[at].1, (at, rows.len()), height);
                }
            }
            // An empty search result keeps the place, because the rows come back.
            None => self.selected = None,
        }
        self.top = self.top.min(last_top(sheet, height));
    }

    fn bring_into_sight(
        &mut self,
        sheet: &Sheet,
        line: usize,
        (at, all): (usize, usize),
        height: usize,
    ) {
        let room = room(sheet.lines.len(), height).max(1);
        // The first row brings what stands above it, and the last one the foot of its box.
        if at == 0 && line < room {
            self.top = 0;
        }
        let line = if at + 1 == all { line + 1 } else { line };
        self.top = self.top.max((line + 1).saturating_sub(room));
        while self.top > 0
            && (line < self.top || head_at(sheet, self.top).is_some() && line == self.top)
        {
            self.top -= 1;
        }
    }

    /// Goes some rows on. Past the last row and before the first one it scrolls, so that what stands
    /// there can be read too.
    pub(crate) fn go(&mut self, by: isize, sheet: &Sheet, height: usize) {
        let rows: Vec<_> = sheet.rows().map(|(id, _)| id.to_owned()).collect();
        let last = rows.len().saturating_sub(1);
        let next = self.at.saturating_add_signed(by).min(last);
        // What stands above a row is read before the row is reached.
        let is_below = by > 0 && self.line(sheet) > shown(sheet, self.top, height).last().copied();
        if rows.is_empty() || next == self.at || is_below {
            self.scroll(by, sheet, height);
        } else {
            self.select(rows[next].clone());
        }
    }

    /// The line of the selected row.
    fn line(&self, sheet: &Sheet) -> Option<usize> {
        let mut rows = sheet.rows();
        rows.find(|(id, _)| Some(*id) == self.selected.as_deref())
            .map(|(_, line)| line)
    }

    /// The selected row, when it can be seen. A key must not act on one that cannot.
    pub(crate) fn seen(&self, sheet: &Sheet, height: usize) -> Option<&str> {
        let line = self.line(sheet)?;
        let is_seen = shown(sheet, self.top, height).contains(&line);
        self.selected.as_deref().filter(|_| is_seen)
    }

    pub(crate) fn go_to_end(&mut self, last: bool, sheet: &Sheet, height: usize) {
        let mut rows = sheet.rows().map(|(id, _)| id.to_owned());
        let row = if last { rows.last() } else { rows.next() };
        if let Some(id) = row {
            self.select(id);
        }
        self.follows = false;
        self.top = if last { last_top(sheet, height) } else { 0 };
    }

    pub(crate) fn scroll(&mut self, by: isize, sheet: &Sheet, height: usize) {
        self.follows = false;
        self.top = self
            .top
            .saturating_add_signed(by)
            .min(last_top(sheet, height));
    }
}

/// The furthest that a sheet can be scrolled.
pub(crate) fn last_top(sheet: &Sheet, height: usize) -> usize {
    sheet
        .lines
        .len()
        .saturating_sub(room(sheet.lines.len(), height))
}
