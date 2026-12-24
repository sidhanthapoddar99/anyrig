//! What a menu of some height has room for besides its sections.

use anyrig_pages::SECTIONS;

use super::foot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    Section(usize),
    Heading(&'static str),
    Gap,
}

/// A shorter menu gives up the foot first, then the blank lines, then the headings. The sections stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Room {
    pub(super) has_foot: bool,
    /// How many of the groups have a blank line above them, from the last one up.
    gaps: usize,
    has_headings: bool,
}

/// How many groups begin with a heading. The first one has none.
fn groups() -> usize {
    (1..SECTIONS.len()).filter(|at| begins(*at)).count()
}

/// Whether a new group begins at this section.
fn begins(at: usize) -> bool {
    at > 0 && SECTIONS[at].group != SECTIONS[at - 1].group
}

impl Room {
    pub(super) fn of(height: usize) -> Self {
        let groups = groups();
        let free = height.saturating_sub(SECTIONS.len());
        let has_headings = free >= groups;
        let free = free - if has_headings { groups } else { 0 };
        let gaps = free.min(groups);
        Self {
            has_foot: free > groups + foot::ROWS,
            gaps,
            has_headings,
        }
    }

    /// The rows from the top. A slim menu has a blank line for each heading, so that no section moves when
    /// it opens.
    pub(super) fn rows(self, is_slim: bool) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut left = groups();
        for (at, section) in SECTIONS.iter().enumerate() {
            if begins(at) {
                if left <= self.gaps {
                    rows.push(Row::Gap);
                }
                left -= 1;
                if self.has_headings {
                    rows.push(if is_slim {
                        Row::Gap
                    } else {
                        Row::Heading(section.group)
                    });
                }
            }
            rows.push(Row::Section(at));
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shorter_menu_gives_up_the_foot_then_the_gaps_then_the_headings() {
        let (sections, groups) = (SECTIONS.len(), groups());
        for height in sections..100 {
            let room = Room::of(height);
            let rows = room.rows(false);
            assert!(rows.len() <= height, "{height}");
            assert_eq!(rows.len(), room.rows(true).len(), "{height}");
            assert!(room.gaps == groups || !room.has_foot, "{height}");
            assert_eq!(room.has_headings, height >= sections + groups, "{height}");
            let its = rows.iter().filter(|row| matches!(row, Row::Section(_)));
            assert_eq!(its.count(), sections);
        }
        assert!(Room::of(sections + 2 * groups + foot::ROWS + 1).has_foot);
    }
}
