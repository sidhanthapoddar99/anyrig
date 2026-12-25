//! The form of a new server while a person fills it in.

use anyrig_actions::{
    ANY,
    form::{Field, paid},
    jobs::Search,
};
use anyrig_types::server::Capacity;

use super::{
    Ask,
    answering::price_of,
    boxes::{Choice, Choose},
};
use crate::app::{App, edit::Dialog, keys::Act, msg::Effect};

impl App {
    /// Opens the selected field: a list where the values are known, and else the row takes the letters.
    pub(super) fn fill(&mut self) -> Vec<Effect> {
        let Some(field) = self.field() else {
            return Vec::new();
        };
        let now = self.desk.form.form.clone();
        let mut choose = Choose {
            field,
            typed: None,
            all: Vec::new(),
            at: None,
            waits_for: None,
            refusal: None,
        };
        match field {
            Field::Account | Field::Capacity => {
                choose.all = self.choices(field);
                let is_now = |one: &Choice| one.value == self.value(field);
                choose.at = Some(choose.all.iter().position(is_now).unwrap_or(0));
                if choose.all.is_empty() {
                    self.said = Some(
                        "There is no account to choose. Press 7 to see how to name one.".to_owned(),
                    );
                    return Vec::new();
                }
            }
            Field::ServerType => {
                let number = self.desk.number();
                choose.typed = Some(now.server_type.clone());
                choose.waits_for = Some(number);
                self.dialog = Some(Dialog::Choose(Box::new(choose)));
                let ask = Ask::Offers(Search {
                    account: now.account,
                    region: now.region,
                    // Each key narrows the list that is here already.
                    need: String::new(),
                    ..Search::default()
                });
                return vec![Effect::Ask {
                    number,
                    ask: Box::new(ask),
                }];
            }
            _ => {
                let filling = &mut self.desk.form;
                let before = filling.form.text(field).cloned().unwrap_or_default();
                filling.typing = Some((field, before));
                return Vec::new();
            }
        }
        self.dialog = Some(Dialog::Choose(Box::new(choose)));
        Vec::new()
    }

    /// The values that a field can have, each with what stands beside it.
    pub(super) fn choices(&self, field: Field) -> Vec<Choice> {
        match field {
            Field::Capacity => [Capacity::OnDemand, Capacity::Spot]
                .map(|it| Choice::of(paid(it), String::new()))
                .into(),
            _ => {
                let accounts = self.snapshot.iter().flat_map(|it| &it.accounts);
                let accounts = accounts
                    .map(|account| Choice::of(&account.name, format!("  {}", account.provider)));
                let mut all: Vec<_> = accounts.collect();
                if !all.is_empty() {
                    let best = Choice::of(ANY, "  let anyrig choose the account".to_owned());
                    all.insert(0, best);
                }
                all
            }
        }
    }

    /// The value that counts in a field with a list, also when the config gives it.
    pub(crate) fn value(&self, field: Field) -> String {
        let form = &self.desk.form;
        if field == Field::Capacity {
            return paid(form.capacity()).to_owned();
        }
        if !form.form.account.is_empty() {
            return form.form.account.clone();
        }
        let default = self.setting("defaults.account");
        let default = default.and_then(|setting| setting.value.as_str());
        default.unwrap_or_default().to_owned()
    }

    /// The next value of a field with a list, or the one before.
    pub(in crate::app) fn step_field(&mut self, field: Field, by: isize) -> Vec<Effect> {
        let all = self.choices(field);
        let now = self.value(field);
        let at = all.iter().position(|one| one.value == now);
        let Some(next) = all.get(match at {
            Some(at) => crate::app::edit::around(at, by, all.len()),
            None => 0,
        }) else {
            return Vec::new();
        };
        let value = next.value.clone();
        self.set(field, value)
    }

    pub(super) fn set(&mut self, field: Field, value: String) -> Vec<Effect> {
        let form = &mut self.desk.form.form;
        if field == Field::Capacity {
            let is_spot = value == paid(Capacity::Spot);
            form.capacity = is_spot.then_some(Capacity::Spot);
        } else if let Some(text) = form.text(field) {
            *text = value;
        }
        self.ask_for_the_price()
    }

    pub(in crate::app) fn ask_for_the_price(&mut self) -> Vec<Effect> {
        let number = self.desk.number();
        let ask = self.desk.form.ask(number, self.now);
        ask.map(|(number, ask)| Effect::Ask {
            number,
            ask: Box::new(ask),
        })
        .into_iter()
        .collect()
    }

    /// Asks again for a price that got old while the form stands there.
    pub(in crate::app) fn keep_the_price(&mut self) -> Vec<Effect> {
        if self.is_on_the_form() && self.desk.form.is_stale(self.now) {
            return self.ask_for_the_price();
        }
        Vec::new()
    }

    /// Something else was opened, so the letters no longer go into the form. What was typed stays.
    pub(in crate::app) fn stop_typing(&mut self) {
        self.desk.form.typing = None;
    }

    /// A key while a field of the form takes the letters.
    pub(in crate::app) fn type_on(&mut self, act: Act) -> Vec<Effect> {
        match act {
            Act::Next(by) => {
                self.stop_typing();
                self.go(crate::app::keys::By::Rows(by));
                return Vec::new();
            }
            Act::Leave => self.desk.form.undo(),
            Act::Erase => {
                self.desk.form.text().map(String::pop);
            }
            Act::EraseAll => {
                self.desk.form.text().map(String::clear);
            }
            _ => return Vec::new(),
        }
        self.ask_for_the_price()
    }

    /// Letters for the form or for a box of this module. False when none of them takes letters.
    pub(in crate::app) fn write_here(&mut self, text: &str) -> Option<Vec<Effect>> {
        if self.dialog.is_none() {
            self.desk.form.text()?.push_str(text);
            return Some(self.ask_for_the_price());
        }
        let number = self.desk.number();
        match self.dialog.as_mut()? {
            Dialog::Choose(choose) => {
                choose.typed.as_mut()?.push_str(text);
                choose.is_typed();
            }
            Dialog::Longer(longer) => {
                longer.time.push_str(text);
                return Some(price_of(longer, number));
            }
            Dialog::Ending(ending) => {
                ending.typed.push_str(text);
                ending.refusal = None;
            }
            Dialog::Kept(its) => {
                its.typed.push_str(text);
                return Some(its.changed(number));
            }
            _ => return None,
        }
        Some(Vec::new())
    }
}
