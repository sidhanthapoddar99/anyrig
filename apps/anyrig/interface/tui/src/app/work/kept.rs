//! Keeping a bucket, a snapshot or an image longer, and deleting it. The box shows what it would cost and what would
//! be lost before anything happens.

use anyrig_actions::jobs::{KeptAct, KeptQuote};
use anyrig_inventory::view::KeptView;
use anyrig_types::{cause::Refusal, id::RecordId, kept::What, words::clean};

use super::{Ask, boxes::Stage};
use crate::app::{App, edit::Dialog, keys::Act, msg::Effect};

/// A later date, or the deletion once its name is typed.
#[derive(Clone, Debug)]
pub(crate) struct KeptBox {
    pub(crate) key: String,
    pub(crate) what: What,
    pub(crate) id: RecordId,
    pub(crate) name: String,
    pub(crate) deletes: bool,
    /// The days that it is kept from now, or its name.
    pub(crate) typed: String,
    pub(crate) quote: Option<KeptQuote>,
    pub(crate) refusal: Option<Refusal>,
    pub(crate) waits_for: Option<u64>,
    pub(crate) stage: Stage,
}

impl KeptBox {
    /// What it asks for as it stands there, and nothing while no number of days is typed.
    fn act(&self) -> Option<KeptAct> {
        let (what, id) = (self.what, self.id.clone());
        if self.deletes {
            return Some(KeptAct::Delete { what, id });
        }
        let days = self.typed.trim().trim_end_matches('d').parse().ok()?;
        (days > 0).then_some(KeptAct::Keep { what, id, days })
    }

    /// Whether everything stands there that it needs, for exactly what is typed now.
    pub(crate) fn is_ready(&self) -> bool {
        let Some(quote) = self.quote.as_ref().filter(|_| self.waits_for.is_none()) else {
            return false;
        };
        let typed = self.typed.trim();
        self.refusal.is_none()
            && self.act().is_some()
            && quote
                .word
                .as_ref()
                .is_none_or(|word| typed == word.trim() || typed == self.id.as_str())
    }

    /// Something else is typed now. A deletion was asked for once, and only its word changes.
    pub(super) fn changed(&mut self, number: u64) -> Vec<Effect> {
        self.refusal = None;
        if self.deletes {
            return Vec::new();
        }
        self.quote = None;
        self.waits_for = None;
        self.look(number)
    }

    fn look(&mut self, number: u64) -> Vec<Effect> {
        let Some(act) = self.act() else {
            return Vec::new();
        };
        self.waits_for = Some(number);
        vec![Effect::Ask {
            number,
            ask: Box::new(Ask::QuoteKept(act)),
        }]
    }

    pub(super) fn heard(&mut self, quote: Result<KeptQuote, Refusal>) {
        self.waits_for = None;
        match quote {
            Ok(quote) => self.quote = Some(quote),
            Err(why) => self.refusal = Some(why),
        }
    }

    /// Goes on, when everything stands there. A later date costs more, so it is asked once more. A deletion had its
    /// name typed for that.
    pub(super) fn go_on(&mut self, number: u64) -> Vec<Effect> {
        if !self.is_ready() {
            return Vec::new();
        }
        if !self.deletes && self.stage == Stage::Open {
            self.stage = Stage::Asking;
            return Vec::new();
        }
        let (Some(act), Some(quote)) = (self.act(), &self.quote) else {
            return Vec::new();
        };
        let ask = Ask::Kept {
            key: self.key.clone(),
            act,
            seen: quote.seen.clone(),
            typed: self.typed.clone(),
        };
        self.stage = Stage::Sent;
        vec![Effect::Ask {
            number,
            ask: Box::new(ask),
        }]
    }
}

impl App {
    /// The kept thing that is selected or opened and not gone yet.
    pub(crate) fn kept(&self) -> Option<&KeptView> {
        let row = self.row()?;
        let mut all = self.snapshot.as_ref()?.kept.iter();
        all.find(|one| one.id.as_str() == row && one.open)
    }

    pub(crate) fn can_keep(&self) -> bool {
        self.kept().is_some()
    }

    /// Opens the box for a key on a kept thing. Nothing when another row is selected.
    pub(super) fn begin_kept(&mut self, act: Act) -> Option<Vec<Effect>> {
        let deletes = act == Act::End;
        let one = self.kept()?;
        let (what, id, name) = (one.what, one.id.clone(), clean(&one.name));
        let mut its = KeptBox {
            key: self.desk.key(),
            what,
            id,
            name,
            deletes,
            typed: String::new(),
            quote: None,
            refusal: None,
            waits_for: None,
            stage: Stage::Open,
        };
        let number = self.desk.number();
        let effects = if deletes {
            its.look(number)
        } else {
            Vec::new()
        };
        self.dialog = Some(Dialog::Kept(Box::new(its)));
        Some(effects)
    }
}
