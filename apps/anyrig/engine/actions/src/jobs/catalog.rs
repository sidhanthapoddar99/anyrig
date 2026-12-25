//! What a screen asks of the catalog: regions, old prices, and where to run a job. It starts nothing.

use anyrig_catalog::choosing::Allowed;
use anyrig_types::{cause::Refusal, server::Capacity};
use serde::Deserialize;

use super::{
    Jobs,
    look::{asking, given, need},
};
use crate::{
    Engine,
    choose::{self, Chosen, Wish},
    form::{Field, Wrong, read},
    given as rules,
    prices::{self, Prices},
    regions::{self, Regions},
    types,
};

/// The question for the regions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RegionSearch {
    pub account: String,
    pub refresh: bool,
}

/// The question for the past of one price.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PriceSearch {
    /// The type, or the model and count of GPUs on a market, such as `1 × RTX 4090`.
    pub what: String,
    pub account: String,
    pub region: String,
    /// Spot when it is left out, because a fixed price has hardly a past.
    pub capacity: Option<Capacity>,
    pub refresh: bool,
}

/// How a job may be paid for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Paid {
    #[default]
    OnDemand,
    Spot,
    Any,
}

impl Paid {
    pub const fn allowed(self) -> Allowed {
        match self {
            Self::OnDemand => Allowed::Only(Capacity::OnDemand),
            Self::Spot => Allowed::Only(Capacity::Spot),
            Self::Any => Allowed::Any,
        }
    }
}

/// What a job needs, as somebody typed it. An empty field was left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct JobSearch {
    /// Such as `cpus=8,mem=32G`.
    pub need: String,
    pub server_type: String,
    /// An account, or `any`.
    pub account: String,
    /// A region, or `any`.
    pub region: String,
    pub near: String,
    pub capacity: Paid,
    /// Such as `4h`.
    pub time: String,
    /// Such as `100G`.
    pub traffic_out: String,
    pub refresh: bool,
}

impl JobSearch {
    fn wish(&self) -> Result<Wish, Wrong> {
        let word = |text: &str| -> Result<Option<String>, Refusal> {
            let read = read(Field::ServerType, text, rules::word);
            read.map_err(|wrong| wrong.refusal)
        };
        Ok(Wish {
            need: need(&self.need)?,
            server_type: word(&self.server_type)?,
            account: given(&self.account),
            region: given(&self.region),
            near: given(&self.near),
            capacity: self.capacity.allowed(),
            time: read(Field::Time, &self.time, rules::time)?,
            traffic_out_gib: read(Field::ServerType, &self.traffic_out, rules::traffic)
                .map_err(|wrong| wrong.refusal)?,
            max_usd: None,
            key: None,
            own_too: true,
            asking: asking(self.refresh),
            more: String::new(),
        })
    }
}

impl Jobs {
    /// The regions of the accounts, with what the kept lists say of each.
    pub fn regions(&self, search: &RegionSearch) -> Result<Regions, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        let (config, account) = (self.0.looking_config()?, given(&search.account));
        let asking = asking(search.refresh);
        regions::list(
            providers,
            home,
            &config,
            account.as_deref(),
            asking,
            regions::LIMIT,
        )
    }

    /// The past of one price.
    pub fn prices(&self, search: &PriceSearch) -> Result<Prices, Refusal> {
        let what = given(&search.what).ok_or_else(|| {
            Refusal::new(
                anyrig_types::cause::Cause::Usage,
                "Nobody said which price is meant",
                "Name a type, such as t3.small",
            )
        })?;
        let question = prices::Question {
            what,
            account: given(&search.account),
            region: given(&search.region),
            capacity: search.capacity.unwrap_or(Capacity::Spot),
            asking: asking(search.refresh),
        };
        let (providers, home) = (self.0.providers, &self.0.home);
        prices::list(
            providers,
            home,
            &self.0.looking_config()?,
            &question,
            prices::LIMIT,
        )
    }

    /// Where this job should run, with the reason and the next best. The project file in force counts, because a
    /// start may follow.
    pub fn choose(&self, search: &JobSearch) -> Result<Chosen, Wrong> {
        let wish = search.wish()?;
        let engine = Engine::open(self.0.providers, self.0.home.clone(), self.0.config()?)?;
        Ok(choose::choose(&engine, self.0.providers, &wish)?)
    }

    /// Asks each account for its own region again where the kept list is no longer true. It is what the service does
    /// by itself while it runs, for the accounts in the config alone.
    pub fn refresh_catalog(&self) -> Result<(), Refusal> {
        let config = self.0.own_config()?;
        if !config.catalog.refresh || config.accounts.is_empty() {
            return Ok(());
        }
        let (providers, home) = (self.0.providers, &self.0.home);
        let all = types::Filter::default();
        types::list(providers, home, &config, &all, types::LIMIT)?;
        Ok(())
    }
}
