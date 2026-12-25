//! What a page asks the providers when it opens. It changes nothing there, and each answer stays until the person
//! asks again.

use anyrig_actions::{accounts::Checked, everything::Holding, jobs::Asking, types::Listing};
use anyrig_money::{Bills, Credits, Report, StillBilling};
use anyrig_types::{cause::Refusal, money::Usd};
use jiff::Timestamp;

use super::{Answer, Ask};
use crate::app::{App, edit::Dialog, msg::Effect};

/// The page whose question can cost money.
const BILL: (&str, &str) = ("spending", "bill");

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
    pub(crate) bills: Look<Bills>,
    pub(crate) credits: Look<Credits>,
    pub(crate) still: Look<StillBilling>,
    /// The same month, grouped in several ways.
    pub(crate) report: Look<Vec<Report>>,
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
        if again && page == BILL && self.asks_to_pay() {
            return Vec::new();
        }
        let number = self.desk.number();
        let looks = &mut self.desk.looks;
        let (begins, ask) = match page {
            ("catalog", "types") => (looks.types.begins(again, number), Ask::Types),
            ("accounts", "cloud") => (looks.accounts.begins(again, number), Ask::Accounts),
            ("servers", "all") => (looks.everything.begins(again, number), Ask::Everything),
            // A page that opens never asks for what can cost money, and without a kept answer nobody knows yet
            // what a question costs.
            BILL if again && looks.bills.said.is_some() => {
                (looks.bills.begins(again, number), Ask::Bills(Asking::Again))
            }
            BILL => (looks.bills.begins(again, number), Ask::Bills(Asking::Kept)),
            ("spending", "credits") => {
                let ask = if again { Asking::Again } else { Asking::IfOld };
                (looks.credits.begins(again, number), Ask::Credits(ask))
            }
            ("spending", "still-billing") => (looks.still.begins(again, number), Ask::StillBilling),
            ("spending", "reports") => (looks.report.begins(again, number), Ask::Reports),
            _ => return Vec::new(),
        };
        let effect = begins.then(|| Effect::Ask {
            number,
            ask: Box::new(ask),
        });
        effect.into_iter().collect()
    }

    /// Opens the question whether to pay for the bill, when asking for it costs something.
    fn asks_to_pay(&mut self) -> bool {
        let looks = &self.desk.looks;
        let Some((bills, _)) = &looks.bills.said else {
            return false;
        };
        if bills.next_question == Usd::ZERO || looks.bills.waits() {
            return false;
        }
        let price = bills.next_question;
        self.said = None;
        self.dialog = Some(Dialog::Pay(price));
        true
    }

    /// The person agreed to the price.
    pub(super) fn pays(&mut self) -> Vec<Effect> {
        let number = self.desk.number();
        if !self.desk.looks.bills.begins(true, number) {
            return Vec::new();
        }
        vec![Effect::Ask {
            number,
            ask: Box::new(Ask::Bills(Asking::Again)),
        }]
    }

    /// Takes an answer to one of these questions, and gives back any other one.
    pub(super) fn seen(&mut self, number: u64, answer: Answer) -> Option<Answer> {
        let (looks, now) = (&mut self.desk.looks, self.now);
        match answer {
            Answer::Types(said) => looks.types.heard(number, said, now),
            Answer::Accounts(said) => looks.accounts.heard(number, said, now),
            Answer::Everything(said) => looks.everything.heard(number, said, now),
            Answer::Bills(said) => looks.bills.heard(number, said, now),
            Answer::Credits(said) => looks.credits.heard(number, said, now),
            Answer::StillBilling(said) => looks.still.heard(number, said, now),
            Answer::Reports(said) => looks.report.heard(number, said, now),
            other => return Some(other),
        }
        None
    }
}
