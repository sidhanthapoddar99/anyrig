//! What a screen asks about money. Each answer is the same one that the command line gives.

use anyrig_config::Config;
use anyrig_money::{
    Ask, Bills, By, CreditChanged, Credits, Format, Month, NewCredit, Report, Rows, StillBilling,
    fetch::How,
};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
};
use jiff::{Timestamp, tz::TimeZone};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Jobs;
use crate::money::{self, Asked, LIMIT, ReadHours, Whose};

/// Whether a provider is asked, for the screens. A page that opens never asks for what costs money.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Asking {
    /// Only what is kept is shown.
    #[default]
    Kept,
    /// What is not kept or is too old is asked for.
    IfOld,
    Again,
}

impl Asking {
    const fn how(self) -> Option<How> {
        match self {
            Self::Kept => None,
            Self::IfOld => Some(How::IfOld),
            Self::Again => Some(How::Again),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BillSearch {
    pub month: Option<Month>,
    pub account: Option<String>,
    pub ask: Asking,
    /// The price that the person saw and said yes to. Without it only a question that costs nothing is asked.
    pub agreed: Usd,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CreditSearch {
    pub ask: Asking,
}

/// What was picked on the page of the reports. Everything is text, so that a wrong one is refused with a
/// sentence.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReportSearch {
    /// Such as `2026-12`. The running one when it is empty.
    pub month: String,
    /// Such as `project` or `label:team`. By project when it is empty.
    pub by: String,
    pub project: String,
    pub account: String,
    /// What comes first, such as `idle`. The cost when it is empty.
    pub sort: String,
    /// For a file: `groups`, `servers`, `runs` or `days`, and `csv` or `json`.
    pub rows: String,
    pub format: String,
}

/// A report as a file. The page saves it, because the service writes nowhere outside the home.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Saved {
    /// Such as `anyrig-2026-12-project.csv`.
    pub name: String,
    pub content: String,
}

fn typed<T: std::str::FromStr<Err = String>>(what: &str, text: &str) -> Result<Option<T>, Refusal> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse().map(Some).map_err(|why| {
        Refusal::new(
            Cause::Usage,
            format!("“{text}” cannot be used as the {what}"),
            format!("Correct it: {why}"),
        )
    })
}

impl ReportSearch {
    fn ask(&self, now: Timestamp, zone: &TimeZone) -> Result<Ask, Refusal> {
        let month = typed("month", &self.month)?.unwrap_or_else(|| Month::at(now, zone));
        let (from, to) = month.edges(zone)?;
        let given = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
        Ok(Ask {
            from,
            to,
            by: typed("grouping", &self.by)?.unwrap_or(By::Project),
            sort: typed("order", &self.sort)?.unwrap_or_default(),
            top: None,
            project: given(&self.project),
            account: given(&self.account),
        })
    }
}

impl Jobs {
    fn person(&self) -> Result<Config, Refusal> {
        Config::read(&self.0.home.config(), self.0.providers.names)
    }

    /// The bill of each account beside anyrig's own count.
    pub fn bills(&self, search: &BillSearch) -> Result<Bills, Refusal> {
        let whose = Whose {
            month: search.month,
            account: search.account.clone(),
        };
        let (providers, home) = (self.0.providers, &self.0.home);
        money::bills(
            providers,
            home,
            &self.person()?,
            &whose,
            search.ask.how().map(|how| Asked {
                how,
                agreed: search.agreed,
            }),
            LIMIT,
        )
    }

    /// What each account has left, and until when.
    pub fn credits(&self, search: CreditSearch) -> Result<Credits, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        money::credits(providers, home, &self.person()?, search.ask.how(), LIMIT)
    }

    pub fn enter_credit(&self, new: &NewCredit) -> Result<CreditChanged, Refusal> {
        let done = money::enter_credit(self.0.providers, &self.0.home, &self.person()?, new)?;
        (self.0.changed)();
        Ok(done)
    }

    pub fn forget_credit(&self, id: &str) -> Result<CreditChanged, Refusal> {
        let done = money::forget_credit(self.0.providers, &self.0.home, &self.person()?, id)?;
        (self.0.changed)();
        Ok(done)
    }

    /// What costs money on the accounts although no server runs.
    pub fn still_billing(&self) -> Result<StillBilling, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        money::still_billing(providers, home, &self.person()?, None, LIMIT)
    }

    /// Where the time and the money went. It asks no provider.
    pub fn report(&self, search: &ReportSearch, hours: ReadHours) -> Result<Report, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        money::report(providers, home, &self.person()?, hours, |now, zone| {
            search.ask(now, zone)
        })
    }

    /// The same as a file for the page to save.
    pub fn report_file(&self, search: &ReportSearch, hours: ReadHours) -> Result<Saved, Refusal> {
        let (providers, home) = (self.0.providers, &self.0.home);
        let rows: Rows = typed("rows", &search.rows)?.unwrap_or_default();
        let format = typed("format", &search.format)?.unwrap_or(Format::Csv);
        let mut name = String::new();
        let ask = |now: Timestamp, zone: &TimeZone| {
            let ask = search.ask(now, zone)?;
            let what = match rows {
                Rows::Groups => ask
                    .by
                    .word()
                    .replace(|c: char| !c.is_ascii_alphanumeric(), "-"),
                rows => rows.word().to_owned(),
            };
            let month = Month::at(ask.from, zone);
            name = format!("anyrig-{month}-{what}.{}", format.word());
            Ok(ask)
        };
        let content =
            money::report_file(providers, home, &self.person()?, hours, ask, (rows, format))?;
        Ok(Saved { name, content })
    }
}
