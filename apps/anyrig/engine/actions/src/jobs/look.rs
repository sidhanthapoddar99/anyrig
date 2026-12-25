//! What a screen asks the providers without changing anything. Every account is asked at once, and none is
//! waited for longer than its limit.

use anyrig_config::{CLOCKS, Config};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::Times,
};
use jiff::tz::TimeZone;
use serde::Deserialize;

use super::{Jobs, Shared};
use crate::{accounts, everything, own, quota, reserved, types};

/// What was typed into the search of the types. An empty field was left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Search {
    pub account: String,
    pub region: String,
    /// Such as `cpus=32,mem=64G`.
    pub need: String,
}

impl Search {
    pub fn filter(&self) -> Result<types::Filter, Refusal> {
        let given = |text: &str| {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        let need = given(&self.need).map(|text| {
            let need = text.parse();
            need.map_err(|why: String| {
                Refusal::new(
                    Cause::Usage,
                    format!("“{text}” cannot be used as a need: {why}"),
                    format!("Correct it. {} is one", crate::need::SHORT),
                )
            })
        });
        Ok(types::Filter {
            account: given(&self.account),
            region: given(&self.region),
            need: need.transpose()?,
            ..types::Filter::default()
        })
    }
}

/// Every account, each in its own region.
fn on_a_screen() -> quota::Whose {
    quota::Whose {
        again: true,
        ..quota::Whose::default()
    }
}

impl Shared {
    /// The person's own config. A broken project file stops a start, and never a look.
    fn own_config(&self) -> Result<Config, Refusal> {
        Config::read(&self.home.config(), self.providers.names)
    }
}

impl Jobs {
    /// Whether each account of the config can be used, and what is missing.
    pub fn accounts(&self) -> Result<Vec<accounts::Checked>, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        let config = self.0.own_config()?;
        Ok(accounts::check(providers, home, &config, accounts::LIMIT))
    }

    /// Asks the person's own servers how they are and keeps what they say. The snapshot shows it from then on. It
    /// gives back what went wrong, and a server that is off is part of that.
    pub fn own_servers(&self) -> Result<Vec<own::check::Trouble>, Refusal> {
        let troubles = own::check::check(self.0.providers, &self.0.home, &[]);
        (self.0.changed)();
        troubles
    }

    /// The types that the accounts can have, cheapest first.
    pub fn types(&self, search: &Search) -> Result<types::Listing, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        let (config, filter) = (self.0.own_config()?, search.filter()?);
        types::list(providers, home, &config, &filter, types::LIMIT)
    }

    /// How many servers each account may have at once, and how many it has.
    pub fn quotas(&self) -> Result<quota::Limits, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        let (config, whose) = (self.0.own_config()?, on_a_screen());
        quota::list(providers, home, &config, &whose, quota::LIMIT)
    }

    /// What the accounts have paid for already.
    pub fn reserved(&self) -> Result<reserved::Listing, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        let (config, whose) = (self.0.own_config()?, on_a_screen());
        let times = Times {
            zone: TimeZone::system(),
            twelve_hours: config.tui.clock == CLOCKS[1],
        };
        reserved::list(providers, home, &config, &whose, &times, reserved::LIMIT)
    }

    /// Everything that can cost money on the accounts, whoever started it.
    pub fn everything(&self) -> Result<Vec<everything::Holding>, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        let config = self.0.own_config()?;
        everything::list(providers, home, &config, None, everything::LIMIT)
    }
}
