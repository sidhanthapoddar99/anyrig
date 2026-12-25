//! `anyrig registry`: what the container images of your accounts take up. It only looks.

use anyrig_actions::{
    Engine, given,
    kept::registry::{Image, Registry, list, show},
};
use anyrig_base::home::Home;
use anyrig_types::{
    cause::Refusal,
    words::{bytes, clean},
};
use clap::Subcommand;
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::PROVIDERS,
    output::{Answer, Output},
    table::table,
};

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// List the repositories of your accounts and their sizes
    Ls {
        /// Only this account in config.toml
        #[arg(long, value_name = "NAME", value_parser = given::word)]
        account: Option<String>,
    },
    /// List the images of one repository. Nothing is deleted: use the provider's own tool for that
    Show {
        /// Its name, as anyrig registry ls writes it
        #[arg(value_parser = given::word)]
        repository: String,
        /// Only this account in config.toml
        #[arg(long, value_name = "NAME", value_parser = given::word)]
        account: Option<String>,
    },
}

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Registries {
    pub(crate) registries: Vec<Registry>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Images {
    /// The newest first.
    pub(crate) images: Vec<Image>,
}

pub(crate) fn run(command: &Command, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    let engine = Engine::open(PROVIDERS, home, config)?;
    match command {
        Command::Ls { account } => {
            let registries = anyrig_actions::run(list(&engine, account.as_deref()))?;
            output.answer(&Registries { registries })
        }
        Command::Show {
            repository,
            account,
        } => {
            let images = anyrig_actions::run(show(&engine, repository, account.as_deref()))?;
            output.answer(&Images { images })
        }
    }
}

fn size(size: Option<u64>) -> String {
    size.map_or_else(|| "not known".to_owned(), bytes)
}

fn day(at: Option<Timestamp>) -> String {
    let day = |at: Timestamp| at.to_string().chars().take(10).collect();
    at.map_or_else(|| "not known".to_owned(), day)
}

impl Answer for Registries {
    fn text(&self) -> String {
        if self.registries.is_empty() {
            return "None of your accounts has a registry that anyrig can look at.\n".to_owned();
        }
        let mut rows = Vec::new();
        let mut text = String::new();
        for registry in &self.registries {
            for one in &registry.repositories {
                rows.push([
                    one.name.clone(),
                    registry.account.clone(),
                    one.images.to_string(),
                    size(one.bytes),
                    day(one.newest),
                ]);
            }
            let account = clean(&registry.account);
            match &registry.problem {
                Some(why) => text.push_str(&format!(
                    "\nAccount {account}: not known. {}\nTo fix it: {}\n",
                    clean(&why.message),
                    clean(&why.fix)
                )),
                None if registry.repositories.is_empty() => {
                    text.push_str(&format!("\nAccount {account} has no repository.\n"));
                }
                None => {}
            }
        }
        if rows.is_empty() {
            return text;
        }
        let columns = [
            ("Repository", false),
            ("Account", false),
            ("Images", true),
            ("Size", true),
            ("Newest", false),
        ];
        table(columns, &rows) + &text
    }
}

impl Answer for Images {
    fn text(&self) -> String {
        let columns = [
            ("Digest", false),
            ("Tags", false),
            ("Size", true),
            ("Pushed", false),
        ];
        let rows: Vec<_> = self
            .images
            .iter()
            .map(|one| {
                [
                    one.digest.clone(),
                    one.tags.join(", "),
                    size(one.bytes),
                    day(one.pushed_at),
                ]
            })
            .collect();
        table(columns, &rows)
    }
}
