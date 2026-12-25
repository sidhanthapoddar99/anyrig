//! What is possible now. The table of keys asks here, so that no key is shown that would do nothing.

use anyrig_actions::form::Field;
use anyrig_config::Kind;

use super::{App, level};
use crate::pages;

impl App {
    pub(crate) fn has_tabs(&self) -> bool {
        self.section().pages.len() > 1
    }

    /// Whether the page has rows to go through or lines to scroll.
    pub(super) fn can_move(&self) -> bool {
        let shown = &self.shown;
        let height = usize::from(shown.layout.body.height);
        shown.main.rows().nth(1).is_some() || level::last_top(&shown.main, height) > 0
    }

    pub(super) fn can_open(&self) -> bool {
        self.what_opens().is_some()
    }

    /// The ID of the selected row, when there is more to say about it.
    pub(super) fn what_opens(&self) -> Option<String> {
        let level = self.level()?;
        let height = usize::from(self.shown.layout.body.height);
        let id = level.seen(&self.shown.main, height)?;
        pages::details(id, &self.cx(level)?).map(|_| id.to_owned())
    }

    pub(super) fn can_fill(&self) -> bool {
        self.field().is_some()
    }

    pub(super) fn can_change(&self) -> bool {
        self.selected_setting().is_some()
    }

    /// Whether left and right change the selected value.
    pub(super) fn can_step(&self) -> bool {
        let is_listed = |field| matches!(field, Field::Account | Field::Capacity);
        self.field().is_some_and(is_listed)
            || self.selected_setting().is_some_and(|setting| {
                matches!(setting.field.kind, Kind::Switch | Kind::Choice { .. })
            })
    }

    pub(super) fn can_default(&self) -> bool {
        self.selected_setting()
            .is_some_and(|setting| setting.line.is_some())
    }

    pub(super) fn can_find(&self) -> bool {
        // These two pages ask for words before there is any table.
        let asks = matches!(
            (self.section().id, self.page().id),
            ("catalog", "prices" | "choose")
        );
        asks || !self.shown.main.columns.is_empty()
    }

    pub(super) fn is_sorted(&self) -> bool {
        self.can_find() && self.level().is_some_and(|level| level.sort.is_some())
    }
}
