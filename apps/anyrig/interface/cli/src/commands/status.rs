//! `anyrig status`: whether anyrig is ready, and what a person has to do first.

use anyrig_actions::accounts::{Checked, LIMIT, check, unasked};
use anyrig_base::home::Home;
use anyrig_config::{Config, Project};
use anyrig_inventory::view::{Problem, ProviderView};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::NodeId,
};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output, problems},
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Status {
    /// Ask no provider, and show only what this computer knows
    #[arg(long, conflicts_with = "policy")]
    offline: bool,
    /// Print the smallest set of rights that anyrig needs at this provider, such as aws
    #[arg(long, value_name = "PROVIDER")]
    policy: Option<String>,
}

/// This computer's anyrig.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "Status")]
pub(crate) struct Ready {
    pub(crate) version: String,
    pub(crate) home: String,
    /// This computer's own ID, made from its public key.
    pub(crate) node: NodeId,
    /// Servers whose end the provider has not confirmed yet, and those whose record cannot be read. Each may
    /// still bill.
    pub(crate) open_servers: usize,
    /// What is kept without a server and what it costs in a month. Nothing when nothing is kept.
    pub(crate) kept: Option<String>,
    /// Every account in the config, as its provider sees it now.
    pub(crate) accounts: Vec<Checked>,
    pub(crate) providers: Vec<ProviderView>,
    /// The project file that is in force in this folder.
    pub(crate) project: Option<Project>,
    /// What needs a person. Empty when all is well.
    pub(crate) problems: Vec<Problem>,
}

/// The rights that a login needs at a provider, and no more.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Rights {
    pub(crate) provider: String,
    /// As the provider takes it.
    pub(crate) policy: Value,
}

impl Answer for Rights {
    fn text(&self) -> String {
        serde_json::to_string_pretty(&self.policy).unwrap_or_default() + "\n"
    }
}

pub(crate) fn run(status: &Status, output: Output) -> Result<(), Refusal> {
    if let Some(provider) = &status.policy {
        return rights(provider, output);
    }
    let now = super::inventory()?.read()?;
    let home = Home::open()?;
    // What is wrong with the file is one of the problems.
    let config = Config::read(&home.config(), PROVIDERS.names).unwrap_or_default();
    let accounts = if status.offline {
        unasked(PROVIDERS, &config)
    } else {
        check(PROVIDERS, &home, &config, LIMIT)
    };
    output.answer(&Ready {
        kept: now.kept_text(),
        version: now.computer.version,
        home: now.computer.home,
        node: now.computer.id,
        open_servers: now.open_servers,
        accounts,
        providers: now.providers,
        project: now.project,
        problems: now.problems,
    })
}

fn rights(provider: &str, output: Output) -> Result<(), Refusal> {
    if !PROVIDERS.names.contains(&provider) {
        return Err(Refusal::new(
            Cause::Usage,
            format!("anyrig knows no provider called {provider}"),
            format!("Use one of: {}", PROVIDERS.names.join(", ")),
        ));
    }
    let title = (PROVIDERS.title)(provider);
    let policy = (PROVIDERS.policy)(provider).ok_or_else(|| {
        Refusal::new(
            Cause::Unsupported,
            format!("This version of anyrig has no list of rights for {title}"),
            "Update anyrig when a version with it is out: anyrig update",
        )
    })?;
    let policy = serde_json::from_str(policy)
        .map_err(|e| Refusal::internal(format!("The rights for {title} cannot be read: {e}")))?;
    output.answer(&Rights {
        provider: provider.to_owned(),
        policy,
    })?;
    if !output.json {
        output.note(&format!(
            "give these rights to the user or role at {title} that your profile logs in as"
        ));
    }
    Ok(())
}

impl Answer for Ready {
    fn text(&self) -> String {
        let mut text = format!(
            "anyrig {}\nhome          {}\nthis computer {}\nopen servers  {}\n",
            self.version, self.home, self.node, self.open_servers
        );
        if let Some(kept) = &self.kept {
            text += &format!("kept          {kept}\n");
        }
        if let Some(project) = &self.project {
            text += &format!("project       {}: {}\n", project.name, project.text());
            text += &format!("its file      {}\n", project.file);
        }
        text += "\n";
        text += &self.accounts();
        text += &self.trials();
        text + &problems(&self.problems)
    }
}

impl Ready {
    fn accounts(&self) -> String {
        if self.accounts.is_empty() {
            return "No account is set up yet. See how: anyrig up --help\n".to_owned();
        }
        let columns = [
            "Account",
            "Provider",
            "Login",
            "Region",
            "State",
            "Account ID",
            "May start",
        ];
        let or_not = |text: &Option<String>| text.clone().unwrap_or_else(|| "-".to_owned());
        let rows = self.accounts.iter().map(|one| {
            let may_start = match one.may_start {
                Some(true) => "yes",
                Some(false) => "no",
                None => "not known",
            };
            [
                one.account.clone(),
                one.title.clone(),
                one.profile.clone(),
                or_not(&one.region),
                one.says.clone(),
                or_not(&one.account_id),
                may_start.to_owned(),
            ]
        });
        let mut text = table(columns.map(|name| (name, false)), &rows.collect::<Vec<_>>());
        for one in &self.accounts {
            for why in &one.missing {
                let message = why.message.trim_end_matches('.');
                text += &format!("\n{}: {message}.\n  To fix it: {}\n", one.account, why.fix);
            }
        }
        text
    }

    /// Which providers nobody has used on a real account, so that a person knows what they are the first to do.
    fn trials(&self) -> String {
        let titles = |is_so: fn(&ProviderView) -> bool| {
            let all = self.providers.iter().filter(|its| is_so(its));
            all.map(|its| its.title.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let untried = titles(|its| its.built && !its.tried);
        let unbuilt = titles(|its| !its.built);
        let mut text = String::new();
        for (what, which) in [
            ("Never tried on a real account", untried),
            ("Not built into this version yet", unbuilt),
        ] {
            if !which.is_empty() {
                text += &format!("\n{what}: {which}.\n");
            }
        }
        text
    }
}
