//! What a screen asks the providers without changing anything. Every account is asked at once, and none is
//! waited for longer than its limit.

use anyrig_catalog::need::{Need, SHORT};
use anyrig_config::Config;
use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
};
use serde::Deserialize;

use super::{Jobs, Shared};
use crate::{
    accounts, everything,
    lists::Asking,
    types::{self, SortBy},
};

/// One question for the types of server, as it was typed. Every face fills in this same form, and an empty field
/// was left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Search {
    pub account: String,
    /// One region, several with commas, or `any`.
    pub region: String,
    /// A region to look around.
    pub near: String,
    /// Such as `cpus=32,mem=64G`.
    pub need: String,
    /// A part of a type's name.
    pub find: String,
    pub capacity: Option<Capacity>,
    pub sort: SortBy,
    /// Ask everybody, also where the kept list is fresh.
    pub refresh: bool,
}

pub(super) fn given(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The words of a field that takes several with commas.
pub(super) fn words(text: &str) -> Vec<String> {
    text.split(',').filter_map(given).collect()
}

/// A need as it was typed, or how to write one.
pub(super) fn need(text: &str) -> Result<Option<Need>, Refusal> {
    let need = given(text).map(|text| {
        let need = text.parse();
        need.map_err(|why: String| {
            Refusal::new(
                Cause::Usage,
                format!("“{text}” cannot be used as a need: {why}"),
                format!("Correct it. {SHORT} is one"),
            )
        })
    });
    need.transpose()
}

impl Search {
    pub fn filter(&self) -> Result<types::Filter, Refusal> {
        Ok(types::Filter {
            account: given(&self.account),
            regions: words(&self.region),
            near: given(&self.near),
            capacity: self.capacity,
            find: given(&self.find),
            need: need(&self.need)?,
            sort: self.sort,
            asking: asking(self.refresh),
        })
    }
}

pub(super) const fn asking(refresh: bool) -> Asking {
    if refresh {
        Asking::Always
    } else {
        Asking::WhenOld
    }
}

impl Shared {
    /// The person's own config. A broken project file stops a start, and never a look.
    pub(super) fn own_config(&self) -> Result<Config, Refusal> {
        Config::read(&self.home.config(), self.providers.names)
    }

    /// The same with the project file in force, so that `any` region means one that the project allows. A broken
    /// file narrows nothing here, because nothing starts from a look.
    pub(super) fn looking_config(&self) -> Result<Config, Refusal> {
        let own = self.own_config()?;
        Ok(self.config().unwrap_or(own))
    }
}

impl Jobs {
    /// Whether each account of the config can be used, and what is missing.
    pub fn accounts(&self) -> Result<Vec<accounts::Checked>, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        let config = self.0.own_config()?;
        Ok(accounts::check(providers, home, &config, accounts::LIMIT))
    }

    /// The types that the accounts can have, cheapest first.
    pub fn types(&self, search: &Search) -> Result<types::Listing, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        let (config, filter) = (self.0.looking_config()?, search.filter()?);
        types::list(providers, home, &config, &filter, types::LIMIT)
    }

    /// Everything that can cost money on the accounts, whoever started it.
    pub fn everything(&self) -> Result<Vec<everything::Holding>, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        let config = self.0.own_config()?;
        everything::list(providers, home, &config, None, everything::LIMIT)
    }
}
