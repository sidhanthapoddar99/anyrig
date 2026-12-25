//! `anyrig image`: disks with the person's tools on them, built from their own recipes.

use std::sync::Arc;

use anyrig_actions::{
    Engine, given,
    kept::{
        build::{Build, BuildPlan, BuiltImage},
        find,
        given::size,
    },
};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_inventory::view::{KeptView, Snapshot};
use anyrig_types::{
    cause::{Cause, Refusal},
    kept::What,
    words::{clean, cost},
};
use clap::Subcommand;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    ask::Consent,
    commands::{
        PROVIDERS,
        kept::{self, Keep, KeepFor, Rm, Which},
    },
    output::{Answer, Output},
    renting::opted_in,
    signals,
    table::facts,
};

#[derive(Debug, Subcommand)]
pub(crate) enum Image {
    /// Build an image from a recipe in config.toml. It rents a server for that, shows the price and asks
    Build(Make),
    /// Build it again, and delete the old one once the new one works
    Refresh(Make),
    /// List the images of this computer, what they cost and their dates
    Ls(Which),
    /// Show one image: its recipe, its age and what it saves
    Show {
        /// Its name or its ID
        #[arg(value_name = "NAME|ID", value_parser = given::word)]
        name: String,
    },
    /// Move its date
    Keep(Keep),
    /// Delete an image, and wait until its provider says that it is gone
    Rm(Rm),
}

#[derive(Debug, clap::Args)]
pub(crate) struct Make {
    /// Its name under [images] in config.toml
    #[arg(value_parser = given::name)]
    name: String,
    #[command(flatten)]
    time: KeepFor,
    /// The size of the server's disk, such as 30G, for a provider that does not say it
    #[arg(long, value_name = "SIZE", value_parser = size)]
    most: Option<u64>,
    /// Do not try a server from the new image. A list says then that nobody has tried it
    #[arg(long)]
    no_try: bool,
    /// Show what it would do and cost, and start nothing
    #[arg(long)]
    dry_run: bool,
    /// Do it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

/// One image, and whether it still is what its recipe says.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Shown {
    pub(crate) image: KeptView,
    /// Whether the recipe's folder has changed since. Nothing when that cannot be told.
    pub(crate) recipe_changed: Option<bool>,
    /// Whether it is older than its `refresh_days` in config.toml.
    pub(crate) is_old: Option<bool>,
}

pub(crate) fn run(image: &Image, output: Output) -> Result<(), Refusal> {
    match image {
        Image::Build(its) => build(its, false, output),
        Image::Refresh(its) => build(its, true, output),
        Image::Ls(its) => kept::ls(What::Image, its, output),
        Image::Show { name } => show(name, output),
        Image::Keep(its) => kept::keep(What::Image, its, output),
        Image::Rm(its) => kept::rm(What::Image, its, output),
    }
}

fn build(its: &Make, replaces: bool, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    opted_in(&config, output)?;
    let consent = match its.dry_run {
        true => None,
        false => Some(Consent::of(its.yes, output)?),
    };
    let engine = Engine::open(PROVIDERS, home, config)?;
    let mut build = Build::of(&engine, &its.name)?;
    build.until = its.time.until();
    build.most = its.most;
    build.tries = !its.no_try;
    if replaces && its.no_try {
        return Err(Refusal::new(
            Cause::Usage,
            "A refresh deletes the old image, so the new one has to be tried first",
            "Leave --no-try out, or use anyrig image build",
        ));
    }
    let provider = build.provider(&engine)?;
    anyrig_actions::run(async {
        let plan = build.plan(&engine, &*provider).await?;
        let Some(consent) = consent else {
            output.answer(&plan)?;
            if !output.json {
                output.note("this was a dry run, so nothing was started");
            }
            return Ok(());
        };
        if !output.json {
            output.print(&plan.text());
            consent.ask("Build it?", "nothing was started")?;
        }
        let asked = Arc::new(Asked::default());
        let told = asked.clone();
        signals::watch(output, move || {
            if told.ask() == 1 && !output.json {
                output.note("stopping. The server of the build is ended first. Press Ctrl+C again to stop at once");
                return None;
            }
            Some(Refusal::new(
                Cause::Stopped,
                "It was stopped at once, so a server of the build may still run and cost money",
                "See it with: anyrig ps. The next start of anyrig settles it, and it ends by itself within an hour",
            ))
        })?;
        let say = |text: &str| {
            if !output.json {
                output.note(text);
            }
        };
        let mut built = build.run(&engine, &*provider, &asked, &say).await?;
        if replaces {
            say("deleting the old image");
            build.replace_old(&engine, &*provider, &mut built).await?;
        }
        output.answer(&built)
    })
}

fn show(name: &str, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    let engine = Engine::open(PROVIDERS, home, config)?;
    // The name means what a start would take. Before one is ready, it means the one that is there.
    let id = match find::to_start_from(&engine, What::Image, name) {
        Ok(record) => record.id,
        Err(_) => find::one(&engine, What::Image, name)?.id,
    };
    let Snapshot { read_at, kept, .. } = super::inventory()?.read()?;
    let image = kept.into_iter().find(|one| one.id == id);
    let image = image.ok_or_else(|| {
        Refusal::new(
            Cause::RecordDamaged,
            format!("The record of image {id} cannot be read"),
            format!("Delete it by its ID: anyrig image rm {id}"),
        )
    })?;
    let own = image.built.as_ref();
    let own = own.and_then(|built| Some((built, engine.config.images.get(&built.list_name)?)));
    let changed = own.and_then(|(built, own)| {
        let now = anyrig_actions::kept::build::recipe_of(own).ok()?;
        Some(now != built.recipe)
    });
    let is_old = own.map(|(_, own)| {
        let age = read_at.duration_since(image.created_at).as_hours() / 24;
        age > i64::from(own.refresh_days)
    });
    output.answer(&Shown {
        image,
        recipe_changed: changed,
        is_old,
    })
}

impl Answer for Shown {
    fn text(&self) -> String {
        let image = &self.image;
        let yes_or_no = |it: Option<bool>, yes: &str, no: &str| match it {
            Some(true) => yes.to_owned(),
            Some(false) => no.to_owned(),
            None => "not known, because config.toml or the folder does not have it".to_owned(),
        };
        let built = image.built.as_ref();
        let tried = built.is_some_and(|built| built.is_tried);
        let setup = built.and_then(|built| built.setup_seconds);
        facts(&[
            ("Image", format!("{}, {}", image.name, image.id)),
            ("State", image.state.word().to_owned()),
            (
                "Tried",
                if tried {
                    "a server from it has worked"
                } else {
                    "no"
                }
                .to_owned(),
            ),
            (
                "Setup saved",
                setup.map_or_else(
                    || "not measured".to_owned(),
                    |seconds| format!("{seconds} s at each start"),
                ),
            ),
            ("Size", kept::size(image)),
            ("In a month", cost(image.per_month)),
            ("Cost so far", cost(image.cost_so_far)),
            (
                "Recipe",
                yes_or_no(
                    self.recipe_changed,
                    "it has changed since",
                    "as it was built",
                ),
            ),
            (
                "Age",
                yes_or_no(
                    self.is_old,
                    "older than its refresh_days, so build it again with anyrig image refresh",
                    "newer than its refresh_days",
                ),
            ),
            ("Date", image.delete_on.to_string()),
        ])
    }
}

impl Answer for BuildPlan {
    fn text(&self) -> String {
        facts(&self.facts())
    }
}

impl Answer for BuiltImage {
    fn text(&self) -> String {
        let name = clean(&self.image.name);
        let mut text = format!("\n{}\n", self.says());
        if !self.replaced.is_empty() {
            let old: Vec<_> = self.replaced.iter().map(ToString::to_string).collect();
            text.push_str(&format!("It replaced {}.\n", old.join(", ")));
        }
        text + &format!("Start a server from it: anyrig up --image {name}\n")
    }
}
