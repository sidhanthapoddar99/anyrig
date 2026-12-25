//! What a page asks the providers when it opens. It changes nothing there, and each answer stays until the person
//! asks again.

use anyrig_actions::{accounts::Checked, everything::Holding, types::Listing};
use anyrig_fleets::{fleet, model, pool};
use anyrig_types::cause::Refusal;
use jiff::Timestamp;

use super::{Answer, Ask};
use crate::app::{App, msg::Effect};

/// One such question, and what was said to it last.
#[derive(Debug)]
pub(crate) struct Look<T> {
    waits_for: Option<u64>,
    /// The last answer that brought something. It stays while a new one is on its way.
    pub(crate) said: Option<(T, Timestamp)>,
    pub(crate) refusal: Option<Refusal>,
}

#[derive(Debug, Default)]
pub(crate) struct Looks {
    pub(crate) types: Look<Listing>,
    pub(crate) accounts: Look<Vec<Checked>>,
    pub(crate) everything: Look<Vec<Holding>>,
    pub(crate) fleets: Look<fleet::Listed>,
    pub(crate) pools: Look<pool::Listed>,
    pub(crate) models: Look<model::Listed>,
}

impl<T> Default for Look<T> {
    fn default() -> Self {
        Self {
            waits_for: None,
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
        let number = self.desk.number();
        let looks = &mut self.desk.looks;
        let (begins, ask) = match page {
            ("catalog", "types") => (looks.types.begins(again, number), Ask::Types),
            ("accounts", "cloud") => (looks.accounts.begins(again, number), Ask::Accounts),
            ("servers", "all") => (looks.everything.begins(again, number), Ask::Everything),
            ("servers", "fleets") => (looks.fleets.begins(again, number), Ask::Fleets),
            ("servers", "kept-ready") => (looks.pools.begins(again, number), Ask::Pools),
            ("servers", "models") => (looks.models.begins(again, number), Ask::Models),
            _ => return Vec::new(),
        };
        let effect = begins.then(|| Effect::Ask {
            number,
            ask: Box::new(ask),
        });
        effect.into_iter().collect()
    }

    /// Reads the open page again with every new snapshot, when it comes from this computer's own records. Those
    /// change while a fleet works, and no provider is asked for them.
    pub(in crate::app) fn look_at_own(&mut self) -> Vec<Effect> {
        let is_own = ["fleets", "kept-ready", "models"].contains(&self.page().id);
        if is_own { self.look(true) } else { Vec::new() }
    }

    /// Takes an answer to one of these questions, and gives back any other one.
    pub(super) fn seen(&mut self, number: u64, answer: Answer) -> Option<Answer> {
        let (looks, now) = (&mut self.desk.looks, self.now);
        match answer {
            Answer::Types(said) => looks.types.heard(number, said, now),
            Answer::Accounts(said) => looks.accounts.heard(number, said, now),
            Answer::Everything(said) => looks.everything.heard(number, said, now),
            Answer::Fleets(said) => looks.fleets.heard(number, said, now),
            Answer::Pools(said) => looks.pools.heard(number, said, now),
            Answer::Models(said) => looks.models.heard(number, said, now),
            other => return Some(other),
        }
        None
    }
}
