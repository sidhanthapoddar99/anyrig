//! How close each account is to what its provider allows, for `anyrig status`. Only what a person should know now
//! stands there. Everything is in `anyrig quotas` and `anyrig status --calls`.

use anyrig_actions::{
    calls::Called,
    quota::{self, AskedLimits, Limit, Whose, list},
};
use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};
use schemars::JsonSchema;
use serde::Serialize;

use super::{PROVIDERS, calls::counted};

#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
pub(crate) struct Close {
    /// The quotas of which at least four fifths are used.
    pub(crate) quotas: Vec<Limit>,
    /// The accounts whose quotas nobody could read, each with the reason.
    pub(crate) unknown: Vec<AskedLimits>,
    /// The limits on calls that anyrig holds back for now.
    pub(crate) calls: Vec<Called>,
}

impl Close {
    pub(crate) fn offline() -> Result<Self, Refusal> {
        let mut calls = counted()?;
        calls.retain(|one| one.holds_until.is_some());
        Ok(Self {
            calls,
            ..Self::default()
        })
    }

    pub(crate) fn ask(home: &Home, config: &Config) -> Result<Self, Refusal> {
        let limits = list(PROVIDERS, home, config, &Whose::default(), quota::LIMIT)?;
        // A provider that has no quotas, or that this version cannot use yet, lacks nothing here.
        let is_unknown = |one: &AskedLimits| {
            let why = one.problem.as_ref();
            why.is_some_and(|why| why.cause != Cause::Unsupported)
        };
        Ok(Self {
            quotas: limits
                .quotas
                .into_iter()
                .filter(|one| one.is_close)
                .collect(),
            unknown: limits.asked.into_iter().filter(is_unknown).collect(),
            ..Self::offline()?
        })
    }

    pub(crate) fn text(&self) -> String {
        let mut text = String::new();
        for one in &self.quotas {
            text += &format!(
                "\n{}: close to a quota. {}.\n",
                one.account,
                clean(&one.says())
            );
            if let Some(more) = &one.more {
                text += &format!("  To ask for more: {}\n", clean(more));
            }
        }
        for one in &self.unknown {
            if let Some(why) = &one.problem {
                let why = clean(why.message.trim_end_matches('.'));
                text += &format!("\n{}: its quotas are not known. {why}.\n", one.account);
            }
        }
        for one in &self.calls {
            text += &format!(
                "\n{} at {}: many calls ({}), and {}.\n",
                one.profile, one.provider, one.name, one.says
            );
        }
        text
    }
}
