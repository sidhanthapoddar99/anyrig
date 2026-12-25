//! Changing a setting: what the person types or chooses, the question before a cap goes up, and the
//! refusal when the value is wrong.

use anyrig_config::{Field, Kind};
use anyrig_inventory::view::{Limit, SettingView, Snapshot, Span};
use anyrig_types::{cause::Refusal, money::Usd};
use serde_json::{Value, json};

use super::work::{
    boxes::{Choose, Ending, Longer, Sure},
    kept::KeptBox,
};
use crate::pages::settings::{typed, words};

/// A box over the page.
#[derive(Clone, Debug)]
pub(crate) enum Dialog {
    Notice(Refusal),
    Edit(Box<Edit>),
    /// A value of the form of a new server.
    Choose(Box<Choose>),
    Sure(Box<Sure>),
    Longer(Box<Longer>),
    Ending(Box<Ending>),
    /// Keeping something longer, or deleting it.
    Kept(Box<KeptBox>),
    /// Whether to stop the start with this key.
    Stop {
        key: String,
        title: String,
    },
    /// Whether to leave while something is at work.
    Leave,
    /// Whether to ask for the bills, which costs about this much.
    Pay(Usd),
}

#[derive(Clone, Debug)]
pub(crate) struct Edit {
    pub(crate) field: Field,
    pub(crate) old: Value,
    default: Value,
    pub(crate) what: What,
    pub(crate) stage: Stage,
    /// The old value stands there marked, and the first letter takes its place.
    pub(crate) marked: bool,
    /// Why the last try was refused.
    pub(crate) refusal: Option<Refusal>,
}

#[derive(Clone, Debug)]
pub(crate) enum What {
    /// What was typed so far.
    Text(String),
    Pick {
        options: Vec<Value>,
        at: usize,
    },
    /// The value is known already, such as the default.
    Set(Value),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Open,
    /// The person is asked once more, because a cap goes up.
    Asking,
    Saving,
}

impl Edit {
    pub(crate) fn new(setting: &SettingView, snapshot: &Snapshot) -> Self {
        let kind = setting.field.kind;
        let what = match kind {
            Kind::Switch => What::Set(json!(setting.value != json!(true))),
            Kind::Choice { of } => {
                pick(of.iter().map(|word| json!(word)).collect(), &setting.value)
            }
            Kind::Account => {
                let names = snapshot.accounts.iter().map(|account| json!(account.name));
                pick(names.chain([Value::Null]).collect(), &setting.value)
            }
            Kind::Hours { .. } | Kind::Minutes { .. } | Kind::Dollars => {
                What::Text(typed(kind, &setting.value))
            }
        };
        Self::with(setting, what)
    }

    pub(crate) fn to_default(setting: &SettingView) -> Self {
        Self::with(setting, What::Set(Value::Null))
    }

    /// The next word of a choice, or the other side of a switch.
    pub(crate) fn stepped(setting: &SettingView, by: isize) -> Self {
        let value = match setting.field.kind {
            Kind::Choice { of } => {
                let at = of.iter().position(|word| setting.value == json!(word));
                json!(of[around(at.unwrap_or(0), by, of.len())])
            }
            _ => json!(setting.value != json!(true)),
        };
        Self::with(setting, What::Set(value))
    }

    fn with(setting: &SettingView, what: What) -> Self {
        Self {
            marked: matches!(&what, What::Text(text) if !text.is_empty()),
            field: setting.field,
            old: setting.value.clone(),
            default: setting.default.clone(),
            what,
            stage: Stage::Open,
            refusal: None,
        }
    }

    /// The value as the config takes it. Nothing typed takes the setting out of the file.
    pub(crate) fn value(&self) -> Value {
        match &self.what {
            What::Set(value) => value.clone(),
            What::Pick { options, at } => options[*at].clone(),
            What::Text(text) => {
                let text = text.trim();
                let text = text.strip_prefix('$').unwrap_or(text).trim();
                match self.field.kind {
                    _ if text.is_empty() => Value::Null,
                    Kind::Hours { .. } | Kind::Minutes { .. } => {
                        text.parse::<u64>().map_or(json!(text), |it| json!(it))
                    }
                    _ => json!(text),
                }
            }
        }
    }

    /// The question to ask, when this would let anyrig spend more than it may now.
    pub(crate) fn question(&self, limits: &[Limit]) -> Option<String> {
        if !self.field.key.starts_with("caps.") {
            return None;
        }
        let new = self.value();
        let dollars = self.field.kind == Kind::Dollars;
        // Beside the amount, how it is written. No cap is higher than any amount.
        let old = self.old.as_u64().unwrap_or(u64::MAX);
        let (amount, new) = match (&new, dollars) {
            (Value::Null, _) => (
                self.default.as_u64().unwrap_or(u64::MAX),
                self.default.clone(),
            ),
            (Value::String(text), true) => {
                let micros = Usd::parse(text)?.micros();
                (micros, json!(micros))
            }
            (value, _) => (value.as_u64()?, value.clone()),
        };
        if amount <= old {
            return None;
        }
        let from = words(self.field.kind, &self.old);
        let to = words(self.field.kind, &new);
        let span = match self.field.key {
            "caps.day" => Span::Day,
            "caps.month" => Span::Month,
            _ => {
                return Some(format!(
                    "Raise the longest time of a server from {from} to {to}?"
                ));
            }
        };
        let covers = match span {
            Span::Day => "the last 24 hours, for all accounts together",
            Span::Month => "this month, for all accounts together",
        };
        let is_other = |limit: &&Limit| {
            let is_shared = limit.account.is_none() && limit.project.is_none();
            limit.cap.is_some() && (!is_shared || limit.span != span)
        };
        let rest = if limits.iter().any(|limit| is_other(&limit)) {
            "Other caps still apply."
        } else {
            "There is no other cap."
        };
        Some(if new.is_null() {
            format!("Remove the cap of {from} on {covers}? {rest}")
        } else {
            format!("Raise the cap on {covers}, from {from} to {to}? {rest}")
        })
    }
}

fn pick(options: Vec<Value>, now: &Value) -> What {
    let at = options.iter().position(|value| value == now).unwrap_or(0);
    What::Pick { options, at }
}

/// One step on in a list whose ends meet.
pub(crate) fn around(at: usize, by: isize, all: usize) -> usize {
    let (at, all) = (at.cast_signed(), all.max(1).cast_signed());
    (at + by).rem_euclid(all).cast_unsigned()
}
