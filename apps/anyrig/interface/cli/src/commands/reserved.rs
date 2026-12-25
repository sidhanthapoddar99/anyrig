//! `anyrig reserved`: what the accounts have paid for already. It looks and never buys.

use anyrig_actions::{
    Engine,
    reserved::{LIMIT, Listing, list},
};
use anyrig_base::home::Home;
use anyrig_types::cause::Refusal;

use crate::{
    commands::{
        PROVIDERS,
        quotas::{Of, nobody_answered, unknown},
    },
    output::{Answer, Output},
    table::table,
};

pub(crate) fn run(of: &Of, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = anyrig_config::Config::read(&home.config(), PROVIDERS.names)?;
    let engine = Engine::open(PROVIDERS, home, config)?;
    let (home, config, times) = (&engine.home, &engine.config, engine.times());
    let listing = list(PROVIDERS, home, config, &of.whose(), &times, LIMIT)?;
    nobody_answered(listing.asked.iter().map(|one| one.problem.as_ref()))?;
    output.answer(&listing)
}

impl Answer for Listing {
    fn text(&self) -> String {
        if self.asked.is_empty() {
            return "No account is set up yet. See how: anyrig up --help\n".to_owned();
        }
        let columns = [
            ("Account", false),
            ("What", false),
            ("Type", false),
            ("Region", false),
            ("Count", true),
            ("Free", true),
            ("Price", true),
            ("Ends", false),
        ];
        let number = |number: Option<u32>| {
            number.map_or_else(|| "not known".to_owned(), |number| number.to_string())
        };
        let or = |text: &Option<String>, other: &str| text.clone().unwrap_or(other.to_owned());
        let rows = self.reserved.iter().map(|one| {
            [
                one.account.clone(),
                one.kind.clone(),
                or(&one.server_type, "any"),
                or(&one.region, "any"),
                number(one.count),
                number(one.free),
                one.price.clone(),
                one.ends_says.clone(),
            ]
        });
        let rows: Vec<_> = rows.collect();
        let mut text = if rows.is_empty() {
            String::new()
        } else {
            table(columns, &rows)
        };
        let wasted = self.reserved.iter().filter(|one| one.is_wasted).count();
        if wasted > 0 {
            text += &format!(
                "\nThe first {wasted} bill also while nobody uses them, and have free places now.\n"
            );
        }
        for one in &self.asked {
            text += &match (&one.problem, &one.old, one.count) {
                (Some(why), ..) => unknown(&one.account, "reservations", why),
                (None, Some(old), _) => format!("\n{}: {old}.\n", one.account),
                (None, None, Some(0)) => format!("\n{} has reserved nothing.\n", one.account),
                (None, None, _) => String::new(),
            };
        }
        text
    }
}
