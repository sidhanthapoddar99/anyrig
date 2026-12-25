//! What a page asks the providers when it opens. It changes nothing there, and each answer stays until the person
//! asks again.

use anyrig_actions::{accounts::Checked, everything::Holding, types::Listing};
use anyrig_types::cause::Refusal;
use anyrig_usage::view::{RunReport, ServersUse};
use jiff::{SignedDuration, Timestamp};

use super::{Answer, Ask};
use crate::app::{App, msg::Effect};

/// What is kept on this computer is read again after this time while its page is open. That asks nobody.
const KEPT: SignedDuration = SignedDuration::from_secs(15);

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
    pub(crate) usage: Look<ServersUse>,
    pub(crate) runs: Look<Vec<RunReport>>,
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

    /// Whether what is kept here was read too long ago.
    fn is_old(&self, now: Timestamp) -> bool {
        let last = self.said.as_ref().filter(|_| self.refusal.is_none());
        last.is_some_and(|(_, at)| now.duration_since(*at) >= KEPT)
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
        let now = self.now;
        let looks = &mut self.desk.looks;
        let (begins, ask) = match page {
            ("catalog", "types") => (looks.types.begins(again, number), Ask::Types),
            ("accounts", "cloud") => (looks.accounts.begins(again, number), Ask::Accounts),
            ("servers", "all") => (looks.everything.begins(again, number), Ask::Everything),
            // Only the person's own r opens a connection to the servers.
            ("servers", "use" | "running") => {
                let begins = again || looks.usage.is_old(now);
                let ask = Ask::Usage {
                    now: again && page.1 == "use",
                };
                (looks.usage.begins(begins, number), ask)
            }
            ("runs", "commands") => {
                let begins = again || looks.runs.is_old(now);
                (looks.runs.begins(begins, number), Ask::Runs)
            }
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
            Answer::Accounts(said) => looks.accounts.heard(number, said, now),
            Answer::Everything(said) => looks.everything.heard(number, said, now),
            Answer::Usage(said) => looks.usage.heard(number, said, now),
            Answer::Runs(said) => looks.runs.heard(number, said, now),
            other => return Some(other),
        }
        None
    }
}
