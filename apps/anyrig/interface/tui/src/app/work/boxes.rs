//! The boxes over the page: what a person chooses, types or agrees to before anything begins.

use anyrig_actions::{
    form::{Field, Wrong},
    jobs::EndQuote,
    types::Offered,
};
use anyrig_catalog::need::Need;
use anyrig_types::{cause::Refusal, id::RecordId};

use super::Quote;
use crate::{app::edit::around, text::width};

/// How far a box is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Open,
    /// The person is asked once more.
    Asking,
    /// It was sent, and nobody has said yet whether it began.
    Sent,
}

/// One value of a list, with what stands beside it, such as its price.
#[derive(Clone, Debug)]
pub(crate) struct Choice {
    pub(crate) value: String,
    pub(crate) beside: String,
    /// What a type has, to look for it by need.
    offered: Option<Offered>,
}

/// A value of the form that comes from a list.
#[derive(Clone, Debug)]
pub(crate) struct Choose {
    pub(crate) field: Field,
    /// What was typed, where any word may be given.
    pub(crate) typed: Option<String>,
    pub(crate) all: Vec<Choice>,
    /// The place in what is shown. Nothing means the typed word itself.
    pub(crate) at: Option<usize>,
    /// The number of the list that is on its way.
    pub(crate) waits_for: Option<u64>,
    /// Why there is no list.
    pub(crate) refusal: Option<Refusal>,
}

/// The whole start, for a person to agree to. It is what they saw, so nothing in it changes any more.
#[derive(Clone, Debug)]
pub(crate) struct Sure {
    pub(crate) key: String,
    pub(crate) quote: Quote,
    pub(crate) stage: Stage,
}

/// How much longer a server should run.
#[derive(Clone, Debug)]
pub(crate) struct Longer {
    pub(crate) key: String,
    pub(crate) id: RecordId,
    pub(crate) name: String,
    /// The account that pays, by its name in the config.
    pub(crate) account: Option<String>,
    pub(crate) project: Option<String>,
    pub(crate) time: String,
    pub(crate) quote: Option<Quote>,
    pub(crate) wrong: Option<Wrong>,
    pub(crate) waits_for: Option<u64>,
    pub(crate) stage: Stage,
}

/// The servers that end, once the right word is typed.
#[derive(Clone, Debug)]
pub(crate) struct Ending {
    pub(crate) key: String,
    pub(crate) ids: Vec<RecordId>,
    pub(crate) typed: String,
    pub(crate) quote: Option<EndQuote>,
    pub(crate) refusal: Option<Refusal>,
    pub(crate) waits_for: Option<u64>,
    pub(crate) stage: Stage,
}

impl Choose {
    /// The need that was typed, such as `cpus=8,mem=32G`, or why it cannot be understood.
    pub(crate) fn need(&self) -> Option<Result<Need, String>> {
        Need::typed(self.typed.as_deref()?)
    }

    /// Those that hold what was typed, or that certainly have what is needed.
    pub(crate) fn shown(&self) -> Vec<&Choice> {
        let all = self.all.iter();
        match self.need() {
            Some(Ok(need)) => {
                let fits = |one: &Offered| need.fits(&one.specs, one.price_per_hour);
                all.filter(|one| one.offered.as_ref().is_some_and(fits))
                    .collect()
            }
            Some(Err(_)) => Vec::new(),
            None => {
                let typed = self.typed.as_deref().unwrap_or_default();
                let typed = typed.trim().to_lowercase();
                all.filter(|one| one.value.to_lowercase().contains(&typed))
                    .collect()
            }
        }
    }

    /// Something else is typed now. For a need, Enter takes the cheapest one, because a need is no type.
    pub(super) fn is_typed(&mut self) {
        let is_need = matches!(self.need(), Some(Ok(_))) && !self.shown().is_empty();
        self.at = is_need.then_some(0);
    }

    pub(crate) fn step(&mut self, by: isize) {
        let all = self.shown().len();
        if all == 0 {
            self.at = None;
            return;
        }
        self.at = Some(match self.at {
            None if by < 0 => all - 1,
            None => 0,
            Some(at) => around(at, by, all),
        });
    }

    /// What Enter takes.
    pub(crate) fn value(&self) -> Option<String> {
        let picked = self.at.and_then(|at| self.shown().get(at).copied());
        let typed = || {
            let typed = self.typed.as_ref().filter(|_| self.need().is_none());
            typed.map(|typed| typed.trim().to_owned())
        };
        picked.map(|one| one.value.clone()).or_else(typed)
    }

    pub(super) fn offered(&mut self, offers: Vec<Offered>) {
        let widest = |of: fn(&Offered) -> &String| {
            let all = offers.iter().map(|one| width(of(one)));
            all.max().unwrap_or(0)
        };
        let names = widest(|one| &one.server_type);
        let prices = widest(|one| &one.price);
        self.all.clear();
        for one in offers {
            // The form says how it is paid, so each type stands there once.
            if self
                .all
                .last()
                .is_some_and(|last| last.value == one.server_type)
            {
                continue;
            }
            let gap = " ".repeat(names - width(&one.server_type) + 2);
            let beside = format!("{gap}{:>prices$}  {}", one.price, one.specs.text());
            self.all.push(Choice {
                value: one.server_type.clone(),
                beside,
                offered: Some(one),
            });
        }
        self.is_typed();
    }
}

impl Choice {
    pub(super) fn of(value: &str, beside: String) -> Self {
        Self {
            value: value.to_owned(),
            beside,
            offered: None,
        }
    }
}

impl Longer {
    /// Whether the price is of the time that is typed now.
    pub(crate) const fn ready(&self) -> Option<&Quote> {
        match (&self.quote, self.waits_for) {
            (Some(quote), None) if self.wrong.is_none() => Some(quote),
            _ => None,
        }
    }
}

impl Ending {
    /// Whether what was typed means these servers. The engine asks the same again before it ends anything.
    pub(crate) fn is_meant(&self) -> bool {
        let typed = self.typed.trim();
        let is_its_id = matches!(self.ids.as_slice(), [one] if one.as_str() == typed);
        let quote = self.quote.as_ref();
        quote.is_some_and(|quote| typed == quote.word.trim() || is_its_id)
    }
}
