//! `anyrig quotas`: how many servers each account may have at once, and how close it is to that.

use anyrig_actions::{
    given,
    quota::{LIMIT, Limits, Whose, list},
};
use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_types::{cause::Refusal, words::clean};

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output},
    table::table,
};

/// Which accounts a question goes to.
#[derive(Debug, clap::Args)]
pub(crate) struct Of {
    /// Only this account in config.toml. The default is every account
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    account: Option<String>,
    /// The region to look in. The default is the region of each account
    #[arg(long, value_parser = given::word)]
    region: Option<String>,
}

impl Of {
    pub(crate) fn whose(&self) -> Whose {
        Whose {
            account: self.account.clone(),
            region: self.region.clone(),
            again: false,
        }
    }
}

pub(crate) fn run(of: &Of, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = Config::read(&home.config(), PROVIDERS.names)?;
    let limits = list(PROVIDERS, &home, &config, &of.whose(), LIMIT)?;
    nobody_answered(limits.asked.iter().map(|one| one.problem.as_ref()))?;
    output.answer(&limits)
}

impl Answer for Limits {
    fn text(&self) -> String {
        if self.asked.is_empty() {
            return "No account is set up yet. See how: anyrig up --help\n".to_owned();
        }
        let columns = [
            ("Account", false),
            ("Region", false),
            ("What", false),
            ("In use", true),
            ("Allowed", true),
            ("", false),
        ];
        let rows = self.quotas.iter().map(|one| {
            [
                one.account.clone(),
                one.region.clone(),
                one.name.clone(),
                one.used_says.clone(),
                one.allowed_says.clone(),
                if one.is_close { "close" } else { "" }.to_owned(),
            ]
        });
        let rows: Vec<_> = rows.collect();
        let mut text = if rows.is_empty() {
            String::new()
        } else {
            table(columns, &rows)
        };
        for one in self.quotas.iter().filter(|one| one.is_close) {
            if let Some(more) = &one.more {
                text += &format!("\nAsk for more of {}: {}\n", clean(&one.name), clean(more));
            }
        }
        for one in &self.asked {
            text += &match (&one.problem, &one.old) {
                (Some(why), _) => unknown(&one.account, "quotas", why),
                (None, Some(old)) => format!("\n{}: {old}.\n", one.account),
                (None, None) => String::new(),
            };
        }
        text
    }
}

/// Without one answer there is no list, and an empty one would look as if there were nothing. These are the problems of
/// the accounts that were asked.
pub(crate) fn nobody_answered<'a>(
    problems: impl Iterator<Item = Option<&'a Refusal>>,
) -> Result<(), Refusal> {
    let all: Option<Vec<_>> = problems.collect();
    match all.unwrap_or_default().first() {
        Some(why) => Err((*why).clone()),
        None => Ok(()),
    }
}

/// What nobody knows of an account is said, because a list without it would look as if there were nothing.
pub(crate) fn unknown(account: &str, what: &str, why: &Refusal) -> String {
    let message = why.message.trim_end_matches('.');
    format!(
        "\n{account}: its {what} are not known. {message}.\n  To fix it: {}\n",
        why.fix
    )
}
