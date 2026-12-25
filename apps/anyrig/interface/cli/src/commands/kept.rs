//! What `anyrig bucket`, `anyrig snapshot` and `anyrig image` share: the list, a later date and the deleting.

use std::io::{self, Write};

use anyrig_actions::{
    Engine, given,
    kept::{
        find::{self, Found},
        given::{Until, day, days},
        make::{self, Kept},
        remove::{Removal, remove, typed},
    },
};
use anyrig_base::home::Home;
use anyrig_inventory::view::{KeptView, Problem, Snapshot};
use anyrig_types::{
    cause::{Cause, Refusal},
    kept::What,
    money::Usd,
    words::{bytes, clean, cost, span},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    ask::Consent,
    commands::PROVIDERS,
    output::{Answer, Output, problems},
    table::{facts, table},
};

/// How long it is kept.
#[derive(Clone, Copy, Debug, clap::Args)]
pub(crate) struct KeepFor {
    /// How long it is kept, counted from now: 30d. caps.keep_days in config.toml is the most
    #[arg(long, value_name = "DAYS", value_parser = days)]
    keep_for: Option<Until>,
    /// The last day that it is kept, such as 2027-01-31
    #[arg(long, value_name = "DAY", value_parser = day, conflicts_with = "keep_for")]
    until: Option<Until>,
}

impl KeepFor {
    pub(crate) fn until(self) -> Option<Until> {
        self.keep_for.or(self.until)
    }
}

/// Which ones to list.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Which {
    /// Also those that are gone
    #[arg(long)]
    all: bool,
}

/// A later or an earlier date.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Keep {
    /// Its name or its ID
    #[arg(value_name = "NAME|ID", value_parser = given::word)]
    name: String,
    /// How long it is kept, counted from now: 30d
    #[arg(long = "for", value_name = "DAYS", value_parser = days, required_unless_present = "until")]
    time: Option<Until>,
    /// The last day that it is kept, such as 2027-01-31
    #[arg(long, value_name = "DAY", value_parser = day, conflicts_with = "time")]
    until: Option<Until>,
    /// Do it without a question
    #[arg(long)]
    yes: bool,
}

/// What to delete.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Rm {
    /// Its name or its ID
    #[arg(value_name = "NAME|ID", value_parser = given::word)]
    name: String,
    /// Show what would be deleted, and delete nothing
    #[arg(long)]
    dry_run: bool,
    /// Do it without a question. A bucket with files needs --files too
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
    /// How many files the bucket holds, to say that they may go with it
    #[arg(long, value_name = "COUNT")]
    files: Option<u64>,
}

/// Buckets, snapshots or images of this computer.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct KeptList {
    #[schemars(with = "String")]
    pub(crate) read_at: Timestamp,
    /// The one whose date comes next first.
    pub(crate) kept: Vec<KeptView>,
    /// What they cost together in a month.
    pub(crate) per_month: Usd,
    /// What needs a person. Empty when all is well.
    pub(crate) problems: Vec<Problem>,
    #[serde(skip)]
    what: Option<What>,
}

pub(crate) fn ls(what: What, ls: &Which, output: Output) -> Result<(), Refusal> {
    let Snapshot {
        read_at,
        mut kept,
        problems,
        ..
    } = super::inventory()?.read()?;
    kept.retain(|one| one.what == what && (one.open || ls.all));
    let sum = kept.iter().map(|one| one.per_month.micros());
    output.answer(&KeptList {
        read_at,
        per_month: Usd::from_micros(sum.fold(0, u64::saturating_add)),
        kept,
        problems,
        what: Some(what),
    })
}

/// The engine and the thing that this name or ID means.
pub(crate) fn open(what: What, name: &str) -> Result<(Engine, Found), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    let engine = Engine::open(PROVIDERS, home, config)?;
    let found = find::one(&engine, what, name)?;
    Ok((engine, found))
}

pub(crate) fn keep(what: What, keep: &Keep, output: Output) -> Result<(), Refusal> {
    let consent = Consent::of(keep.yes, output)?;
    let (engine, found) = open(what, &keep.name)?;
    let until = keep.time.or(keep.until);
    let until =
        until.ok_or_else(|| Refusal::new(Cause::Usage, "No date was given", "Add --for 30d"))?;
    let record = found.clone().on_record()?;
    let now = Kept::done(record, Vec::new(), &engine)?;
    if !output.json {
        output.print(&facts(&now.facts()));
        let date = engine.times().whole(until.moment(engine.now())?);
        consent.ask(&format!("Move its date to {date}?"), "its date stays")?;
    }
    let kept = anyrig_actions::run(make::keep(&engine, &found, until))?;
    for one in kept.settled.iter().filter(|_| !output.json) {
        output.note(&one.text());
    }
    output.answer(&kept)
}

pub(crate) fn rm(what: What, rm: &Rm, output: Output) -> Result<(), Refusal> {
    let consent = match rm.dry_run {
        true => None,
        false => Some(Consent::of(rm.yes, output)?),
    };
    // An error in config.toml must not keep a person from deleting what costs money.
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let found = find::one(&engine, what, &rm.name)?;
    let mut removal = anyrig_actions::run(Removal::of(&engine, &found))?;
    let Some(consent) = consent else {
        output.answer(&removal)?;
        if !output.json {
            output.note("this was a dry run, so nothing was deleted");
        }
        return Ok(());
    };
    let mut files = rm.files;
    if found.open && consent == Consent::Ask {
        output.print(&facts(&removal.facts()));
        if removal.files.unwrap_or(0) > 0 {
            ask_for_the_name(removal.name.as_deref().unwrap_or(removal.id.as_str()))?;
        } else {
            consent.ask("Delete it?", "it stays")?;
        }
        // The person has seen the number, and another one by then is refused.
        files = files.or(removal.files);
    }
    anyrig_actions::run(remove(&engine, &found, files))?;
    removal.planned = false;
    output.answer(&removal)
}

/// Files in a bucket may exist nowhere else, so a single letter does not delete them.
fn ask_for_the_name(name: &str) -> Result<(), Refusal> {
    let mut out = io::stdout().lock();
    let _ = write!(
        out,
        "\nIts files go with it. Type {} to delete it: ",
        clean(name)
    )
    .and_then(|()| out.flush());
    let mut answer = String::new();
    io::stdin()
        .read_line(&mut answer)
        .map_err(|e| Refusal::internal(format!("The answer could not be read: {e}")))?;
    typed(name, &answer)
}

/// Such as "in 12d 4h", and for one that is past it how long.
fn date(one: &KeptView, now: Timestamp) -> String {
    let left = one.delete_on.duration_since(now);
    if !one.open {
        "gone".to_owned()
    } else if left.is_negative() {
        format!("{} ago", span(left.abs()))
    } else {
        format!("in {}", span(left))
    }
}

pub(crate) fn size(one: &KeptView) -> String {
    match one.bytes {
        Some(size) if one.size_is_most => format!("at most {}", bytes(size)),
        Some(size) => bytes(size),
        None => "not known yet".to_owned(),
    }
}

impl Answer for KeptList {
    fn text(&self) -> String {
        let word = self.what.map_or("kept thing", What::word);
        if self.kept.is_empty() {
            return format!("No {word} is kept.\n{}", problems(&self.problems));
        }
        let columns = [
            ("Name", false),
            ("State", false),
            (
                match self.what {
                    Some(What::Bucket) => "For",
                    Some(What::Image) => "Recipe",
                    _ => "Of server",
                },
                false,
            ),
            ("Account", false),
            ("Region", false),
            ("Size", true),
            ("A month", true),
            ("ID", false),
            ("Date", false),
        ];
        let row = |one: &KeptView| {
            let own = match (one.use_for, &one.built, &one.of) {
                (Some(use_for), _, _) => use_for.word().to_owned(),
                (None, Some(built), _) if built.is_tried => "tried".to_owned(),
                (None, Some(_), _) => "not tried".to_owned(),
                (None, None, Some(server)) => server.to_string(),
                (None, None, None) => String::new(),
            };
            [
                one.name.clone(),
                one.state.word().to_owned(),
                own,
                one.account
                    .clone()
                    .unwrap_or_else(|| "not in config.toml".to_owned()),
                one.region.clone(),
                size(one),
                cost(one.per_month),
                one.id.to_string(),
                date(one, self.read_at),
            ]
        };
        let rows: Vec<_> = self.kept.iter().map(row).collect();
        let sum = cost(self.per_month);
        format!(
            "{}\nTogether {sum} a month.\n{}",
            table(columns, &rows),
            problems(&self.problems)
        )
    }
}

impl Answer for Kept {
    fn text(&self) -> String {
        if self.planned {
            facts(&self.facts())
        } else {
            format!("\n{}\n", self.says())
        }
    }
}

impl Answer for Removal {
    fn text(&self) -> String {
        if self.planned {
            facts(&self.facts())
        } else {
            format!("\n{}\n", self.says())
        }
    }
}
