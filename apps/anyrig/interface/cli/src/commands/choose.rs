//! `anyrig choose`: where a job should run, and why. It only looks.

use anyrig_actions::{
    Engine,
    choose::{Chosen, Wish, choose},
    given,
};
use anyrig_base::home::Home;
use anyrig_catalog::need::Need;
use anyrig_types::{cause::Refusal, words::cost};
use jiff::SignedDuration;

use crate::{
    commands::{PROVIDERS, types::Age},
    output::{Answer, Output},
    renting::{Place, StartFrom},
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
    start: StartFrom,
    #[command(flatten)]
    age: Age,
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
        sends: Vec::new(),
        among: None,
        but: Vec::new(),
        max_usd: None,
        key: None,
        size: None,
        asking: asked.age.asking(),
        from: asked.start.record(&engine, output)?,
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
        lines.extend(machine.host.clone().map(|host| ("Whose machine", host)));
        lines.extend([
            ("Expected cost", known(self.expected)),
            ("Most it can cost", known(self.most)),
        ]);
        lines.extend(self.command.clone().map(|its| ("Start it", its)));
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
            text += &format!("{}: {}. {}\n", one.account, one.says, one.fix);
        }
        if let Some(own) = self.own_says() {
            text += &format!("{own}\n");
        }
        for note in &self.notes {
            text += &format!("{note}\n");
        }
        text
    }
}
