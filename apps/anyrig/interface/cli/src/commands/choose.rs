//! `anyrig choose`: where a job should run, and why. It only looks.

use anyrig_actions::{
    Engine,
    choose::{Chosen, Wish, choose},
    given,
};
use anyrig_base::home::Home;
use anyrig_catalog::{choosing::Allowed, need::Need};
use anyrig_types::{cause::Refusal, server::Capacity, words::cost};
use jiff::SignedDuration;

use crate::{
    commands::{PROVIDERS, types::Age},
    output::{Answer, Output},
    table::facts,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Choose {
    /// What it needs: cpus=32,mem=64G. Also gpu=1, gpu-model=A10G, gpu-mem=24G, arch=arm64, and usd=2 for the most
    /// that an hour may cost
    #[arg(long, value_name = "NEED", required_unless_present = "server_type")]
    need: Option<Need>,
    /// Only this type, by the provider's own word for it
    #[arg(long = "type", value_name = "TYPE", value_parser = given::word)]
    server_type: Option<String>,
    /// How long it runs: 2h, or 90m. An hour at least. The default is defaults.hours in config.toml
    #[arg(long = "for", value_name = "TIME", value_parser = given::time)]
    time: Option<SignedDuration>,
    #[command(flatten)]
    place: Place,
    #[command(flatten)]
    age: Age,
}

/// Where a job may run, for a choice alone and for a start.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Place {
    /// The account in config.toml that pays, or the word any for all of them. The default is defaults.account, and
    /// all of them when that is not set
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    pub(crate) account: Option<String>,
    /// Where it runs, or the word any for every region that is on. The default is the region of each account
    #[arg(long, value_parser = given::word)]
    pub(crate) region: Option<String>,
    /// Look in the country of this region, or else in the nearest one
    #[arg(long, value_name = "REGION", value_parser = given::word, conflicts_with = "region")]
    pub(crate) near: Option<String>,
    /// How it may be paid for. A spot server is cheaper, and the provider may take it back at any time
    #[arg(long, value_enum, value_name = "HOW", default_value = "on-demand")]
    pub(crate) capacity: Paid,
    /// How much it sends to the internet, such as 100G. Then its cost counts too
    #[arg(long, value_name = "AMOUNT", value_parser = given::traffic)]
    pub(crate) traffic_out: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Paid {
    OnDemand,
    Spot,
    /// Whichever is cheaper
    Any,
}

impl Paid {
    pub(crate) const fn allowed(self) -> Allowed {
        match self {
            Self::OnDemand => Allowed::Only(Capacity::OnDemand),
            Self::Spot => Allowed::Only(Capacity::Spot),
            Self::Any => Allowed::Any,
        }
    }
}

pub(crate) fn run(asked: &Choose, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    // A start may follow, so the project's rules count here as they do there.
    let config = super::config(&home)?;
    let engine = Engine::open(PROVIDERS, home, config)?;
    let place = &asked.place;
    let wish = Wish {
        need: asked.need.clone(),
        server_type: asked.server_type.clone(),
        account: place.account.clone(),
        region: place.region.clone(),
        near: place.near.clone(),
        capacity: place.capacity.allowed(),
        time: asked.time,
        traffic_out_gib: place.traffic_out,
        max_usd: None,
        key: None,
        own_too: true,
        asking: asked.age.asking(),
        more: String::new(),
    };
    output.answer(&choose(&engine, PROVIDERS, &wish)?)
}

impl Answer for Chosen {
    fn text(&self) -> String {
        let known = |amount: Option<_>| amount.map_or_else(|| "not known".to_owned(), cost);
        let machine = &self.machine;
        let mut lines = vec![("Machine", machine.name.clone())];
        lines.extend(machine.region.clone().map(|region| ("Region", region)));
        lines.extend([
            ("Expected cost", known(self.expected)),
            ("Most it can cost", known(self.most)),
        ]);
        let start = match &machine.own_server {
            Some(server) => Some(("Use it", format!("anyrig exec {server} -- <command>"))),
            None => self.command.clone().map(|its| ("Start it", its)),
        };
        lines.extend(start);
        if let Some(next) = &self.next {
            lines.push(("Next best", next.says.clone()));
            lines.extend(next.command.clone().map(|command| ("", command)));
        }
        let mut text = format!("{}\n\n{}", self.reason, facts(&lines));
        let out = &self.left_out;
        if !out.counts.is_empty() {
            let counts = out
                .counts
                .iter()
                .map(|(why, count)| format!("{count} {why}"));
            text += &format!("\nLeft out: {}\n", counts.collect::<Vec<_>>().join(", "));
        }
        for one in &out.accounts {
            text += &format!("{}: {}\n", one.account, one.says);
        }
        for note in &self.notes {
            text += &format!("{note}\n");
        }
        text
    }
}
