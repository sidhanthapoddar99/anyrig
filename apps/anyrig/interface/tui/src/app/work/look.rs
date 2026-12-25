//! What a page asks the providers when it opens. It changes nothing there, and each answer stays until the person
//! asks again.

use anyrig_actions::{
    accounts::Checked,
    choose::Chosen,
    everything::Holding,
    jobs::{JobSearch, PriceSearch},
    prices::Prices,
    regions::Regions,
    types::Listing,
};
use anyrig_types::cause::Refusal;
use jiff::Timestamp;

use super::{Answer, Ask};
use crate::app::{App, msg::Effect};

/// One such question, and what was said to it last.
#[derive(Debug)]
pub(crate) struct Look<T> {
    waits_for: Option<u64>,
    /// What was typed for it, on a page that asks for something.
    pub(crate) typed: String,
    /// The last answer that brought something. It stays while a new one is on its way.
    pub(crate) said: Option<(T, Timestamp)>,
    pub(crate) refusal: Option<Refusal>,
}

#[derive(Debug, Default)]
pub(crate) struct Looks {
    pub(crate) types: Look<Listing>,
    pub(crate) regions: Look<Regions>,
    pub(crate) prices: Look<Prices>,
    pub(crate) choose: Look<Chosen>,
    pub(crate) accounts: Look<Vec<Checked>>,
    pub(crate) everything: Look<Vec<Holding>>,
}

impl<T> Default for Look<T> {
    fn default() -> Self {
        Self {
            waits_for: None,
            typed: String::new(),
            said: None,
            refusal: None,
        }
    }
}

impl<T> Look<T> {
    pub(crate) const fn waits(&self) -> bool {
        self.waits_for.is_some()
    }

    const fn is_new(&self) -> bool {
        self.waits_for.is_none() && self.said.is_none() && self.refusal.is_none()
    }

    /// Whether to ask now. A question that is on its way is never asked twice.
    fn begins(&mut self, again: bool, number: u64) -> bool {
        let begins = self.is_new() || again && self.waits_for.is_none();
        if begins {
            self.waits_for = Some(number);
        }
        begins
    }

    /// The same for a page that needs words first. Other words are another question, so the answer to the ones
    /// before goes away with them.
    fn begins_with(&mut self, typed: &str, again: bool, number: u64) -> bool {
        if typed.is_empty() {
            return false;
        }
        if self.typed != typed {
            *self = Self {
                typed: typed.to_owned(),
                ..Self::default()
            };
        }
        self.begins(again, number)
    }

    fn heard(&mut self, number: u64, answer: Result<T, Refusal>, now: Timestamp) {
        if self.waits_for != Some(number) {
            return;
        }
        self.waits_for = None;
        match answer {
            Ok(said) => {
                self.said = Some((said, now));
                self.refusal = None;
            }
            Err(why) => self.refusal = Some(why),
        }
    }
}

impl App {
    /// Asks what the page that is open now shows, when nobody has asked yet, or when the person asks again.
    pub(in crate::app) fn look(&mut self, again: bool) -> Vec<Effect> {
        if self.snapshot.is_none() || self.shown.layout.is_small {
            return Vec::new();
        }
        let page = (self.section().id, self.page().id);
        // While somebody types, the words are not whole yet.
        let typed = match self.level() {
            Some(level) if level.item.is_none() && !self.searching => level.find.trim().to_owned(),
            _ => String::new(),
        };
        let number = self.desk.number();
        let looks = &mut self.desk.looks;
        let (begins, ask) = match page {
            ("catalog", "types") => (looks.types.begins(again, number), Ask::Types { again }),
            ("catalog", "regions") => (looks.regions.begins(again, number), Ask::Regions { again }),
            ("catalog", "prices") => {
                let begins = looks.prices.begins_with(&typed, again, number);
                let search = PriceSearch {
                    refresh: again,
                    ..crate::pages::prices::search(&typed)
                };
                (begins, Ask::Prices(search))
            }
            ("catalog", "choose") => {
                let begins = looks.choose.begins_with(&typed, again, number);
                let search = JobSearch {
                    refresh: again,
                    ..crate::pages::choose::search(&typed)
                };
                (begins, Ask::Choose(search))
            }
            ("accounts", "cloud") => (looks.accounts.begins(again, number), Ask::Accounts),
            ("servers", "all") => (looks.everything.begins(again, number), Ask::Everything),
            _ => return Vec::new(),
        };
        let effect = begins.then(|| Effect::Ask {
            number,
            ask: Box::new(ask),
        });
        effect.into_iter().collect()
    }

    /// Takes an answer to one of these questions, and gives back any other one.
    pub(super) fn seen(&mut self, number: u64, answer: Answer) -> Option<Answer> {
        let (looks, now) = (&mut self.desk.looks, self.now);
        match answer {
            Answer::Types(said) => looks.types.heard(number, said, now),
            Answer::Regions(said) => looks.regions.heard(number, said, now),
            Answer::Prices(said) => looks.prices.heard(number, said, now),
            Answer::Chosen(said) => {
                looks.choose.heard(number, said.map(|chosen| *chosen), now);
            }
            Answer::Accounts(said) => looks.accounts.heard(number, said, now),
            Answer::Everything(said) => looks.everything.heard(number, said, now),
            other => return Some(other),
        }
        None
    }
}
