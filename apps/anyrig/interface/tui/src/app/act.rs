//! What each act does to the state.

use super::{
    App,
    edit::{Dialog, Edit, Stage, What, around},
    keys::{Act, By},
    level::Level,
    msg::Effect,
};
use anyrig_inventory::view::Limit;
use anyrig_pages::SECTIONS;

impl App {
    pub(super) fn act(&mut self, act: Act) -> Vec<Effect> {
        self.said = None;
        match act {
            Act::Quit => return self.quit(),
            Act::Pause if self.desk.is_at_work() => {
                // A pause would stop the work too, while its server runs on and costs money.
                self.said = Some("anyrig is at work, so it cannot pause now.".to_owned());
            }
            Act::Pause => return vec![Effect::Pause],
            Act::Read => {
                self.said = Some("Reading everything again.".to_owned());
                let mut effects = self.look(true);
                effects.push(Effect::Read);
                return effects;
            }
            Act::Section(at) => self.go_to(at),
            Act::Tab(by) => {
                let next = around(self.tab(), by, self.section().pages.len());
                self.tabs[self.section] = next;
            }
            Act::Menu(by) => {
                self.section = around(self.section, by, SECTIONS.len());
                self.before_help = None;
            }
            Act::IntoPage => self.in_menu = false,
            Act::IntoMenu => {
                if !self.close() {
                    self.in_menu = true;
                }
            }
            Act::Back => self.back(),
            Act::Move(by) => self.go(by),
            Act::Open => self.open(),
            Act::Find => self.searching = true,
            Act::Sort | Act::Turn => self.sort(act),
            Act::Step(by) if self.field().is_some() => {
                return self
                    .field()
                    .map(|field| self.step_field(field, by))
                    .unwrap_or_default();
            }
            Act::Change | Act::Step(_) | Act::Default => return self.change(act),
            Act::Fill | Act::Mark | Act::Longer | Act::End | Act::Stop | Act::Forget => {
                return self.begin(act);
            }
            Act::Next(_) => return self.type_on(act),
            Act::Keep | Act::Leave | Act::Erase | Act::EraseAll | Act::Pick(_) => {
                return self.answer(act);
            }
        }
        Vec::new()
    }

    /// Goes to a section, at the page that was open there. Help goes back to where the person was.
    pub(super) fn go_to(&mut self, section: usize) {
        let was_in_menu = std::mem::take(&mut self.in_menu);
        let is_help = SECTIONS[section].id == "help";
        if section != self.section {
            self.before_help = is_help.then_some(self.section);
            self.section = section;
        } else if is_help && !was_in_menu {
            self.section = self.before_help.take().unwrap_or(0);
        }
    }

    /// Leaves an opened row. False when none is open.
    pub(super) fn close(&mut self) -> bool {
        let here = self.here();
        match self.levels.get_mut(&here) {
            Some(levels) if levels.len() > 1 => levels.pop().is_some(),
            _ => false,
        }
    }

    fn back(&mut self) {
        if !self.level_mut().find.is_empty() {
            self.level_mut().find.clear();
        } else if self.close() {
            // The row it was opened from is selected again.
        } else if !self.desk.picked.is_empty() {
            self.desk.picked.clear();
        } else if let Some(before) = self.before_help.take() {
            self.section = before;
        } else {
            self.in_menu = true;
        }
    }

    fn open(&mut self) {
        if let Some(id) = self.what_opens() {
            let here = self.here();
            self.levels.entry(here).or_default().push(Level::of(id));
        }
    }

    pub(super) fn go(&mut self, by: By) {
        let height = usize::from(self.shown.layout.body.height);
        let sheet = std::mem::take(&mut self.shown.main);
        let level = self.level_mut();
        match by {
            By::Rows(by) => level.go(by, &sheet, height),
            By::Pages(by) => {
                let page = height.saturating_sub(4).max(1).cast_signed();
                level.go(by * page, &sheet, height);
            }
            By::First => level.go_to_end(false, &sheet, height),
            By::Last => level.go_to_end(true, &sheet, height),
        }
        self.shown.main = sheet;
    }

    fn sort(&mut self, act: Act) {
        let columns = self.shown.main.columns.clone();
        let next = |at: usize| columns.iter().find(|column| **column > at).copied();
        let level = self.level_mut();
        level.sort = match (act, level.sort) {
            (Act::Turn, Some((at, turned))) => Some((at, !turned)),
            (_, None) => columns.first().map(|at| (*at, false)),
            // After the last column the page's own order comes back.
            (_, Some((at, _))) => next(at).map(|at| (at, false)),
        };
    }

    /// Sorts by the column that was clicked, and the other way round at the second click.
    pub(super) fn sort_by(&mut self, column: usize) {
        let level = self.level_mut();
        level.sort = match level.sort {
            Some((at, turned)) if at == column => Some((at, !turned)),
            _ => Some((column, false)),
        };
    }

    fn change(&mut self, act: Act) -> Vec<Effect> {
        if self.saving.is_some() {
            return Vec::new();
        }
        let (Some(setting), Some(snapshot)) = (self.selected_setting(), &self.snapshot) else {
            return Vec::new();
        };
        let edit = match act {
            Act::Default => Edit::to_default(setting),
            Act::Step(by) => Edit::stepped(setting, by),
            _ => Edit::new(setting, snapshot),
        };
        if matches!(edit.what, What::Set(_)) {
            return self.submit(edit);
        }
        self.dialog = Some(Dialog::Edit(Box::new(edit)));
        Vec::new()
    }

    pub(crate) fn limits(&self) -> &[Limit] {
        self.snapshot
            .as_ref()
            .map_or(&[], |it| it.limits.as_slice())
    }

    /// Saves it, or asks first when a cap goes up.
    fn submit(&mut self, mut edit: Edit) -> Vec<Effect> {
        if edit.stage == Stage::Open && edit.question(self.limits()).is_some() {
            edit.stage = Stage::Asking;
            edit.refusal = None;
            self.dialog = Some(Dialog::Edit(Box::new(edit)));
            return Vec::new();
        }
        let (key, value) = (edit.field.key, edit.value());
        self.saving = Some(key);
        // What was known already is saved without a word, so the keys go on working.
        if !matches!(edit.what, What::Set(_)) {
            edit.stage = Stage::Saving;
            self.dialog = Some(Dialog::Edit(Box::new(edit)));
        }
        vec![Effect::Change { key, value }]
    }

    /// A key in a search or in a dialog.
    fn answer(&mut self, act: Act) -> Vec<Effect> {
        let Some(dialog) = self.dialog.take() else {
            if self.searching {
                self.search(act);
                return Vec::new();
            }
            return self.type_on(act);
        };
        let Dialog::Edit(mut edit) = dialog else {
            return self.answer_box(act, dialog);
        };
        match (act, &mut edit.what) {
            (Act::Keep, _) => return self.submit(*edit),
            (Act::Leave, What::Text(_)) if edit.stage == Stage::Asking => edit.stage = Stage::Open,
            (Act::Leave, _) => {
                self.preview = None;
                return Vec::new();
            }
            (Act::Erase, What::Text(text)) if !edit.marked => {
                text.pop();
                edit.refusal = None;
            }
            (Act::Erase | Act::EraseAll, What::Text(text)) => {
                text.clear();
                edit.marked = false;
                edit.refusal = None;
            }
            (Act::Pick(by), What::Pick { options, at }) => *at = around(*at, by, options.len()),
            _ => {}
        }
        self.dialog = Some(Dialog::Edit(edit));
        self.look_at_the_choice();
        Vec::new()
    }

    /// The colours change while the person moves over their names.
    pub(super) fn look_at_the_choice(&mut self) {
        if let Some(Dialog::Edit(edit)) = &self.dialog
            && edit.field.key == super::THEME
        {
            self.preview = edit.value().as_str().map(str::to_owned);
        }
    }

    fn search(&mut self, act: Act) {
        let find = &mut self.level_mut().find;
        match act {
            Act::Erase => {
                find.pop();
            }
            Act::EraseAll => find.clear(),
            Act::Leave => {
                find.clear();
                self.searching = false;
            }
            _ => self.searching = false,
        }
    }
}
