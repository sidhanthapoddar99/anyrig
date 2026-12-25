//! `anyrig types`: which servers the accounts can have, by what they need and what they cost.

use anyrig_actions::{
    Asking,
    choose::Machine,
    given,
    types::{Filter, LIMIT, Listing, SortBy, list},
};
use anyrig_base::home::Home;
use anyrig_catalog::need::Need;
use anyrig_types::{cause::Refusal, words::count};
use jiff::SignedDuration;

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
    /// The region to look in. Give the option again for another one, or give the word any for every region that is
    /// on. The default is the region of each account
    #[arg(long, value_parser = given::word)]
    region: Vec<String>,
    /// Look in the country of this region, or else in the nearest one, and say how far each is
    #[arg(long, value_name = "REGION", value_parser = given::word, conflicts_with = "region")]
    near: Option<String>,
    /// What comes first: the lowest price now, the lowest price for each GPU, the most memory or, with --near, the
    /// shortest way
    #[arg(long, value_enum, value_name = "BY", default_value = "price")]
    sort: By,
    /// Only types that are paid for this way
    #[arg(long, value_enum, value_name = "HOW")]
    capacity: Option<How>,
    #[command(flatten)]
    age: Age,
    /// Show every one of them. With --json they are all there anyway
    #[arg(long)]
    all: bool,
}

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(crate) enum By {
    Price,
    GpuPrice,
    Memory,
    Distance,
}

impl By {
    const fn sort(self) -> SortBy {
        match self {
            Self::Price => SortBy::Price,
            Self::GpuPrice => SortBy::GpuPrice,
            Self::Memory => SortBy::Memory,
            Self::Distance => SortBy::Distance,
        }
    }
}

/// Whether the kept answers are good enough.
#[derive(Clone, Copy, Debug, clap::Args)]
pub(crate) struct Age {
    /// Ask every provider again, also where the kept list is new enough
    #[arg(long)]
    refresh: bool,
    /// Ask nobody, and show what is kept with its age
    #[arg(long, conflicts_with = "refresh")]
    offline: bool,
}

impl Age {
    pub(crate) const fn asking(self) -> Asking {
        match (self.refresh, self.offline) {
            (true, _) => Asking::Always,
            (_, true) => Asking::Never,
            _ => Asking::WhenOld,
        }
    }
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
    let config = super::looking_config(&home)?;
    let filter = Filter {
        account: types.account.clone(),
        regions: types.region.clone(),
        near: types.near.clone(),
        capacity: types.capacity.and_then(How::only),
        find: types.find.clone(),
        need: types.need.clone(),
        sort: types.sort.sort(),
        asking: types.age.asking(),
    };
    let listing = list(PROVIDERS, &home, &config, &filter, LIMIT)?;
    // Without one answer there is no list, and an empty one would look as if nothing fitted.
    if listing
        .asked
        .iter()
        .all(|one| one.problem.is_some() && one.as_of.is_none())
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
                ("Also", false),
            ];
            let rows = all.iter().take(self.most).map(|one| {
                [
                    one.server_type.clone(),
                    one.has.cpus.clone(),
                    one.has.memory.clone(),
                    one.has.gpus.clone(),
                    one.has.arch.clone(),
                    match &one.old {
                        Some(age) => format!("{}, {age} ago", one.price),
                        None => one.price.clone(),
                    },
                    anyrig_actions::form::paid(one.capacity).to_owned(),
                    one.account.clone(),
                    match one.distance_km {
                        Some(km) => format!("{}, {km} km", one.region),
                        None => one.region.clone(),
                    },
                    one.also(),
                ]
            });
            table(columns, &rows.collect::<Vec<_>>())
        };
        if all.len() > self.most {
            text += &format!(
                "\nThese are the first {} of {}. See the rest: --all, or ask for less: --need\n",
                self.most,
                all.len()
            );
        }
        // The price is asked for anew then, and nothing starts without a yes.
        let first = all.first().and_then(|one| {
            let machine = Machine {
                account: Some(one.account.clone()),
                region: Some(one.region.clone()),
                server_type: Some(one.server_type.clone()),
                capacity: Some(one.capacity),
                ..Machine::default()
            };
            machine.command(SignedDuration::from_hours(2))
        });
        if let Some(command) = first {
            text += &format!("\nStart the first one: {command}\n");
        }
        text.push('\n');
        for one in &self.listing.asked {
            let region = one.region.as_deref().unwrap_or("no region");
            text += &match (&one.problem, &one.age) {
                (Some(why), Some(age)) => format!(
                    "{}: the provider did not answer for {region}, so this list is {age} old. {}. To fix it: {}\n",
                    one.account,
                    why.message.trim_end_matches('.'),
                    why.fix
                ),
                (Some(why), None) => format!(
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
            let note = one.note.as_ref();
            text += &note.map_or_else(String::new, |note| format!("{note}\n"));
        }
        text
    }
}
