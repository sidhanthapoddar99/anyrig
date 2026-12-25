//! `anyrig prices`: what a type cost over the last days.

use anyrig_actions::{
    given,
    prices::{LIMIT, Prices as Past, Question, line, list},
};
use anyrig_base::home::Home;
use anyrig_types::cause::{Cause, Refusal};

use crate::{
    commands::{PROVIDERS, types::Age},
    output::{Answer, Output},
    renting::How,
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Prices {
    /// The provider's own word for the type, or the model and count of GPUs on a market, such as "1 × RTX 4090"
    #[arg(value_name = "TYPE", value_parser = given::word)]
    what: String,
    /// Only the price at this account in config.toml. The default is every account
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    account: Option<String>,
    /// The region to look in. The default is the region of each account
    #[arg(long, value_parser = given::word)]
    region: Option<String>,
    /// How it is paid for
    #[arg(long, value_enum, value_name = "HOW", default_value = "spot")]
    capacity: How,
    #[command(flatten)]
    age: Age,
}

pub(crate) fn run(prices: &Prices, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::looking_config(&home)?;
    let capacity = prices.capacity.only().ok_or_else(|| {
        Refusal::new(
            Cause::Usage,
            "The past of a price is the one of a single kind",
            "Say --capacity spot or --capacity on-demand",
        )
    })?;
    let question = Question {
        what: prices.what.clone(),
        account: prices.account.clone(),
        region: prices.region.clone(),
        capacity,
        asking: prices.age.asking(),
    };
    output.answer(&list(PROVIDERS, &home, &config, &question, LIMIT)?)
}

impl Answer for Past {
    fn text(&self) -> String {
        let columns = [
            ("Region", false),
            ("Now", true),
            ("Lowest", true),
            ("Highest", true),
            ("Taken back", false),
            ("The last 30 days", false),
            ("Account", false),
        ];
        let rows = self.prices.iter().map(|one| {
            [
                one.region.clone(),
                one.now_text.clone(),
                one.lowest_text.clone(),
                one.highest_text.clone(),
                one.taken_back.clone(),
                line(&one.line),
                one.account.clone(),
            ]
        });
        let paid = anyrig_actions::form::paid(self.capacity);
        let mut text = format!("{}, {paid}\n\n", self.what);
        text += &table(columns, &rows.collect::<Vec<_>>());
        text.push('\n');
        for one in &self.prices {
            let days = one.line.iter().flatten().count();
            text += &format!(
                "{}, {}: {}, {days} of {} days are known\n",
                one.account,
                one.region,
                one.source.word(),
                self.days
            );
        }
        for one in &self.problems {
            text += &format!("{}: {}\n", one.account, one.problem.message);
        }
        text
    }
}
