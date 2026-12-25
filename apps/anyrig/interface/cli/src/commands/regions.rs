//! `anyrig regions`: where the accounts can rent.

use anyrig_actions::{
    given,
    regions::{LIMIT, Regions as Listed, list},
};
use anyrig_base::home::Home;
use anyrig_types::cause::Refusal;

use crate::{
    commands::{PROVIDERS, types::Age},
    output::{Answer, Output},
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Regions {
    /// Only the regions of this account in config.toml. The default is every account
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    account: Option<String>,
    #[command(flatten)]
    age: Age,
}

pub(crate) fn run(regions: &Regions, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::looking_config(&home)?;
    let account = regions.account.as_deref();
    let listed = list(
        PROVIDERS,
        &home,
        &config,
        account,
        regions.age.asking(),
        LIMIT,
    )?;
    // Without one answer there is no list, and an empty one would look as if there were no region.
    if listed.regions.is_empty()
        && let Some(why) = listed.asked.iter().find_map(|one| one.problem.clone())
    {
        return Err(why);
    }
    output.answer(&listed)
}

impl Answer for Listed {
    fn text(&self) -> String {
        let columns = [
            ("Region", false),
            ("Place", false),
            ("Turned on", false),
            ("Types", true),
            ("Cheapest GPU", false),
            ("Account", false),
        ];
        let rows = self.regions.iter().map(|one| {
            let place = [&one.place, &one.country].into_iter().flatten().cloned();
            [
                one.name.clone(),
                place.collect::<Vec<_>>().join(", "),
                one.on.clone(),
                one.types_text.clone(),
                one.cheapest_gpu_text.clone(),
                one.account.clone(),
            ]
        });
        let mut text = table(columns, &rows.collect::<Vec<_>>());
        text.push('\n');
        for one in &self.asked {
            text += &match (&one.problem, &one.age) {
                (Some(why), _) => format!(
                    "{}: no regions. {}. To fix it: {}\n",
                    one.account,
                    why.message.trim_end_matches('.'),
                    why.fix
                ),
                (None, Some(age)) => format!(
                    "{}: {} regions, from a list that is {age} old\n",
                    one.account, one.regions
                ),
                (None, None) => format!("{}: no regions\n", one.account),
            };
        }
        text + "See the types of every region that is on: anyrig types --region any\n"
    }
}
