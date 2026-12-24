//! What a click, the wheel and a moving mouse do. The places come from the same layout that is drawn.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use super::{App, Dialog, What, keys::Place, msg::Effect};
use crate::shell::spots::{self, On};

const WHEEL: isize = 3;

impl App {
    /// Nothing when the screen stays as it is.
    pub(super) fn mouse(&mut self, event: MouseEvent) -> Option<Vec<Effect>> {
        let at = (event.column, event.row);
        if matches!(self.place(), Place::Small | Place::Saving) {
            return None;
        }
        match event.kind {
            MouseEventKind::Moved => {
                let before = self.mouse_at.and_then(|at| spots::at(self, at));
                self.mouse_at = Some(at);
                let now = spots::at(self, at);
                (before != now).then(Vec::new)
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.mouse_at = Some(at);
                let spot = spots::at(self, at)?;
                Some(self.click(spot.on))
            }
            MouseEventKind::ScrollDown => self.wheel(at, WHEEL),
            MouseEventKind::ScrollUp => self.wheel(at, -WHEEL),
            _ => None,
        }
    }

    fn click(&mut self, on: On) -> Vec<Effect> {
        match on {
            On::Act(act) => return self.act(act),
            On::Section(at) => {
                self.searching = false;
                self.go_to(at);
            }
            On::Tab(at) => {
                self.searching = false;
                self.in_menu = false;
                self.tabs[self.section] = at;
            }
            On::Head(column) => self.sort_by(column),
            On::Choice(choice) => {
                if let Some(Dialog::Edit(edit)) = &mut self.dialog
                    && let What::Pick { at, .. } = &mut edit.what
                {
                    if *at == choice {
                        return self.act(super::keys::Act::Keep);
                    }
                    *at = choice;
                }
                self.look_at_the_choice();
            }
            On::Row(id) => {
                let had_the_keys = !self.in_menu;
                self.in_menu = false;
                self.searching = false;
                let level = self.level_mut();
                if had_the_keys && level.selected.as_ref() == Some(&id) {
                    // The second click does what Enter does.
                    if self.can_open() {
                        return self.act(super::keys::Act::Open);
                    }
                    if self.can_change() {
                        return self.act(super::keys::Act::Change);
                    }
                } else {
                    level.select(id);
                }
            }
        }
        Vec::new()
    }

    fn wheel(&mut self, (x, y): (u16, u16), by: isize) -> Option<Vec<Effect>> {
        if self.dialog.is_some() {
            return None;
        }
        let layout = self.shown.layout;
        let at = ratatui::layout::Position { x, y };
        let before = self.level().map(|level| (level.top, level.side_top));
        if let Some(side) = layout.side.filter(|side| side.contains(at)) {
            let last = super::level::last_top(&self.shown.side, usize::from(side.height));
            let level = self.level_mut();
            level.side_top = level.side_top.saturating_add_signed(by).min(last);
        } else if layout.body.contains(at) {
            let sheet = std::mem::take(&mut self.shown.main);
            self.level_mut()
                .scroll(by, &sheet, usize::from(layout.body.height));
            self.shown.main = sheet;
        }
        let after = self.level().map(|level| (level.top, level.side_top));
        (before != after).then(Vec::new)
    }
}
