//! `anyrig credits`: what each account has left and until when, and the credits that a person types in.

use anyrig_actions::money::{self, LIMIT};
use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_money::{CreditChanged, CreditState, CreditView, NewCredit, fetch::How};
use anyrig_types::{cause::Refusal, words::clean};

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output},
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Credits {
    #[command(subcommand)]
    command: Option<Change>,
    /// Ask the providers again, also when their last answer is less than an hour old. That costs nothing
    #[arg(long)]
    refresh: bool,
}

#[derive(Debug, clap::Subcommand)]
enum Change {
    /// Keep a credit that its provider does not tell. It opens no room under a cap
    Add {
        /// The account in config.toml that it pays for
        #[arg(long, value_name = "NAME")]
        account: String,
        /// What to call it, such as "Startup credit"
        #[arg(long, value_name = "TEXT")]
        name: String,
        /// How much is left of it now, such as 300
        #[arg(long, value_name = "NUMBER")]
        amount: String,
        /// Its unit: usd, or such as "compute units"
        #[arg(long, value_name = "UNIT", default_value = "usd")]
        unit: String,
        /// Its last day, such as 2027-03-31. Leave it out when nobody knows it
        #[arg(
            long,
            value_name = "DAY",
            default_value = "",
            hide_default_value = true
        )]
        expires: String,
    },
    /// Take a credit away that was typed in
    Remove {
        /// Its ID, as the list shows it
        id: String,
    },
}

pub(crate) fn run(asked: &Credits, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = Config::read(&home.config(), PROVIDERS.names)?;
    match &asked.command {
        None => {
            let how = if asked.refresh {
                How::Again
            } else {
                How::IfOld
            };
            output.answer(&money::credits(
                PROVIDERS,
                &home,
                &config,
                Some(how),
                LIMIT,
            )?)
        }
        Some(Change::Add {
            account,
            name,
            amount,
            unit,
            expires,
        }) => {
            let new = NewCredit {
                account: account.clone(),
                name: name.clone(),
                amount: amount.clone(),
                unit: unit.clone(),
                expires: expires.clone(),
            };
            output.answer(&money::enter_credit(PROVIDERS, &home, &config, &new)?)
        }
        Some(Change::Remove { id }) => {
            output.answer(&money::forget_credit(PROVIDERS, &home, &config, id)?)
        }
    }
}

impl Answer for CreditChanged {
    fn text(&self) -> String {
        format!("{}.\n", clean(&self.says))
    }
}

fn row(account: &str, one: &CreditView) -> [String; 7] {
    let at_most = if one.at_most { "at most " } else { "" };
    [
        account.to_owned(),
        one.name.clone(),
        // The rate stands in the same cell as the dollars that it makes.
        format!("{at_most}{}", one.left.text()),
        match one.state {
            CreditState::Live => one.expires_text.clone(),
            state => format!("{}, {}", state.word(), one.expires_text),
        },
        one.lasts_seconds
            .map_or_else(|| "-".to_owned(), super::cost::hours),
        one.source.word().to_owned(),
        one.id.clone(),
    ]
}

impl Answer for anyrig_money::Credits {
    fn text(&self) -> String {
        let accounts = self.accounts.iter();
        let rows = accounts.flat_map(|its| its.credits.iter().map(|one| row(&its.account, one)));
        let rows: Vec<_> = rows.collect();
        let mut text = if rows.is_empty() {
            String::new()
        } else {
            let columns = [
                ("Account", false),
                ("Credit", false),
                ("Left", false),
                ("Expires", false),
                ("Lasts, at its use now", true),
                ("From", false),
                ("ID", false),
            ];
            table(columns, &rows) + "\n"
        };
        for warning in &self.warnings {
            text += &format!("Note: {}\n", clean(warning));
        }
        for its in &self.accounts {
            let account = clean(&its.account);
            if !its.says.is_empty() {
                text += &format!("{account}: {}.\n", its.says);
            }
            if let Some(why) = &its.problem {
                text += &format!(
                    "{account}: {}. To fix it: {}\n",
                    clean(why.message.trim_end_matches('.')),
                    clean(&why.fix)
                );
            }
        }
        if rows.is_empty() {
            text += "Enter one: anyrig credits add --account <name> --name \"Startup credit\" --amount 300 \
                     --expires 2027-03-31\n";
        }
        text
    }
}
