//! The form of a new server: what is typed, and the price that belongs to it.

use anyrig_actions::form::{Field, Form, Wrong};
use anyrig_types::{cause::Refusal, server::Capacity};
use jiff::{SignedDuration, Timestamp};

use super::{Ask, Quote};

/// The end that a price names moves on with the clock, and what is left of a cap changes. So it is asked for
/// again after this long.
const STALE: SignedDuration = SignedDuration::from_secs(60);

#[derive(Debug)]
pub(crate) struct Filling {
    pub(crate) form: Form,
    /// The field that takes the letters now, and what stood in it before.
    pub(crate) typing: Option<(Field, String)>,
    /// The last price that was heard, also when the form has changed since. It stands there dim then, so
    /// nothing moves.
    pub(crate) quote: Option<Quote>,
    /// Why there is no price for what is typed.
    pub(crate) wrong: Option<Wrong>,
    /// What the last answer was about.
    answered: Option<Form>,
    waits_for: Option<u64>,
    asked_at: Timestamp,
}

impl Filling {
    pub(super) fn new(now: Timestamp) -> Self {
        Self {
            form: Form::default(),
            typing: None,
            quote: None,
            wrong: None,
            answered: None,
            waits_for: None,
            asked_at: now,
        }
    }

    pub(crate) const fn capacity(&self) -> Capacity {
        match self.form.capacity {
            Some(capacity) => capacity,
            None => Capacity::OnDemand,
        }
    }

    /// Without a type there is nothing to ask a price for.
    pub(crate) fn is_empty(&self) -> bool {
        self.form.server_type.trim().is_empty()
    }

    /// Whether the last answer is about exactly what is typed now.
    fn is_answered(&self) -> bool {
        self.answered.as_ref() == Some(&self.form)
    }

    /// Whether a price is on its way.
    pub(crate) fn waits(&self) -> bool {
        !self.is_empty() && !self.is_answered()
    }

    /// The price of exactly what is typed now.
    pub(crate) fn ready(&self) -> Option<&Quote> {
        let is_ready = !self.is_empty() && self.is_answered() && self.wrong.is_none();
        self.quote.as_ref().filter(|_| is_ready)
    }

    /// The refusal that stands beside this field.
    pub(crate) fn wrong_at(&self, field: Field) -> Option<&Refusal> {
        let wrong = self.wrong.as_ref()?;
        (wrong.field == Some(field)).then_some(&wrong.refusal)
    }

    /// Asks for the price of what is typed now.
    pub(super) fn ask(&mut self, number: u64, now: Timestamp) -> Option<(u64, Ask)> {
        self.waits_for = None;
        if self.is_empty() {
            self.quote = None;
            self.wrong = None;
            self.answered = None;
            return None;
        }
        self.waits_for = Some(number);
        self.asked_at = now;
        Some((number, Ask::QuoteStart(self.form.clone())))
    }

    /// Whether the price should be asked for again, because it is old.
    pub(super) fn is_stale(&self, now: Timestamp) -> bool {
        self.waits_for.is_none() && !self.is_empty() && now.duration_since(self.asked_at) >= STALE
    }

    /// Takes a price, unless something was typed since it was asked for.
    pub(super) fn heard(&mut self, number: u64, quote: Result<Quote, Wrong>) {
        if self.waits_for != Some(number) {
            return;
        }
        self.waits_for = None;
        self.answered = Some(self.form.clone());
        match quote {
            Ok(quote) => {
                self.quote = Some(quote);
                self.wrong = None;
            }
            Err(wrong) => self.wrong = Some(wrong),
        }
    }

    /// The start was refused at the last moment, for a reason that its price did not show.
    pub(super) fn refused(&mut self, wrong: Wrong) {
        self.answered = Some(self.form.clone());
        self.waits_for = None;
        self.wrong = Some(wrong);
    }

    /// The next server gets a name of its own. Everything else can stay the same.
    pub(super) fn begun(&mut self) {
        self.form.name.clear();
        self.form.description.clear();
    }

    pub(super) fn text(&mut self) -> Option<&mut String> {
        let (field, _) = self.typing.as_ref()?;
        self.form.text(*field)
    }

    /// Puts back what stood there before.
    pub(super) fn undo(&mut self) {
        if let Some((field, before)) = self.typing.take()
            && let Some(text) = self.form.text(field)
        {
            *text = before;
        }
    }
}
