//! `anyrig types`: which servers the accounts can have, by what they need and what they cost.

use anyrig_actions::{
    given,
    need::Need,
    types::{Filter, LIMIT, Listing, list},
};
use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_types::{cause::Refusal, words::count};

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output},
    renting::How,
    table::table,
};

/// As many as fit on a screen with what stands around them.
const SHOWN: usize = 40;

#[derive(Debug, clap::Args)]
pub(crate) struct Types {
    /// Only types that certainly have at least this: cpus=32,mem=64G. Also gpu=1, gpu-model=A10G, gpu-mem=24G,
    /// arch=arm64, and usd=2 for the most that an hour may cost
    #[arg(long, value_name = "NEED")]
    need: Option<Need>,
    /// Only types with this in their name
    #[arg(long, value_name = "TEXT", value_parser = given::word)]
    find: Option<String>,
    /// Only the types of this account in config.toml. The default is every account
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    account: Option<String>,
    /// The region to look in. The default is the region of each account
    #[arg(long, value_parser = given::word)]
    region: Option<String>,
    /// Only types that are paid for this way
    #[arg(long, value_enum, value_name = "HOW")]
    capacity: Option<How>,
    /// Show every one of them. With --json they are all there anyway
    #[arg(long)]
    all: bool,
}

/// The list, and how much of it a person sees.
#[derive(serde::Serialize)]
struct Shown {
    #[serde(flatten)]
    listing: Listing,
    #[serde(skip)]
    most: usize,
}

pub(crate) fn run(types: &Types, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = Config::read(&home.config(), PROVIDERS.names)?;
    let filter = Filter {
        account: types.account.clone(),
        region: types.region.clone(),
        capacity: types.capacity.and_then(How::only),
        find: types.find.clone(),
        need: types.need.clone(),
    };
    let listing = list(PROVIDERS, &home, &config, &filter, LIMIT)?;
    // Without one answer there is no list, and an empty one would look as if nothing fitted.
    if listing.asked.iter().all(|one| one.problem.is_some())
        && let Some(why) = listing.asked.iter().find_map(|one| one.problem.clone())
    {
        return Err(why);
    }
    let most = if types.all { usize::MAX } else { SHOWN };
    output.answer(&Shown { listing, most })
}

impl Answer for Shown {
    fn text(&self) -> String {
        let all = &self.listing.types;
        let mut text = if all.is_empty() {
            "No type fits.\n".to_owned()
        } else {
            let columns = [
                ("Type", false),
                ("CPUs", true),
                ("Memory", true),
                ("GPU", false),
                ("Architecture", false),
                ("Price", true),
                ("Paid", false),
                ("Account", false),
                ("Region", false),
            ];
            let rows = all.iter().take(self.most).map(|one| {
                [
                    one.server_type.clone(),
                    one.has.cpus.clone(),
                    one.has.memory.clone(),
                    one.has.gpus.clone(),
                    one.has.arch.clone(),
                    one.price.clone(),
                    anyrig_actions::form::paid(one.capacity).to_owned(),
                    one.account.clone(),
                    one.region.clone(),
                ]
            });
            table(columns, &rows.collect::<Vec<_>>())
        };
        if all.len() > self.most {
            text += &format!(
                "\nThese are the {} cheapest of {}. See the rest: --all, or ask for less: --need\n",
                self.most,
                all.len()
            );
        }
        text.push('\n');
        for one in &self.listing.asked {
            let region = one.region.as_deref().unwrap_or("no region");
            text += &match (&one.problem, &one.age) {
                (Some(why), _) => format!(
                    "{}: no list. {}. To fix it: {}\n",
                    one.account,
                    why.message.trim_end_matches('.'),
                    why.fix
                ),
                (None, Some(age)) => format!(
                    "{}: {} in {region}, from a list that is {age} old\n",
                    one.account,
                    count(one.types, "type")
                ),
                (None, None) => format!("{}: no types in {region}\n", one.account),
            };
            if let Some(why) = &one.old {
                text += &format!("{}: an old list. {why}\n", one.account);
            }
        }
        text
    }
}
