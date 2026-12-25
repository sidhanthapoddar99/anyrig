//! `anyrig bucket`: places for files that stay when a server is gone.

mod text;

use std::{
    io::{self, IsTerminal},
    sync::Arc,
};

use anyrig_actions::{
    Engine, given,
    kept::{
        copy::{before_copy, copy},
        given::{Place, Until, days, place, size},
        make::{Kept, WantedBucket, make},
        remove::{self, Cleaned, files_text, look},
    },
};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    kept::{UseFor, What},
    words::{bytes, clean},
};
use clap::{Subcommand, ValueEnum};
use jiff::Timestamp;

use crate::{
    ask::{Consent, ask_for_strangers},
    commands::{
        PROVIDERS,
        kept::{self, Keep, KeepFor, Rm, Which},
    },
    output::{Answer, Output},
    renting::opted_in,
    signals,
};

/// The names of the files that a person sees before they go.
const NAMES: usize = 20;

#[derive(Debug, Subcommand)]
pub(crate) enum Bucket {
    /// Make a bucket that nobody else can read. It shows the price first, and asks
    Make(Make),
    /// List the buckets of this computer, what they cost and their dates
    Ls {
        #[command(flatten)]
        ls: Which,
        /// Read their sizes from the provider now, instead of once a day
        #[arg(long)]
        now: bool,
    },
    /// Look into a bucket or a folder of it now
    Show {
        /// Its name or its ID
        #[arg(value_name = "NAME|ID", value_parser = given::word)]
        name: String,
        /// A folder in it
        #[arg(default_value = "", hide_default_value = true)]
        folder: String,
    },
    /// Copy files between a bucket and a server or this computer. No .env file goes
    Copy(Copy),
    /// Delete old files of a bucket. It shows them first, and asks
    Clean(Clean),
    /// Move its date
    Keep(Keep),
    /// Delete a bucket with everything in it
    Rm(Rm),
}

#[derive(Debug, clap::Args)]
pub(crate) struct Make {
    /// What to call it here. The provider sees a random name
    #[arg(value_parser = given::name)]
    name: String,
    /// The account in config.toml that pays. The default is defaults.account
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    account: Option<String>,
    /// Where it lies. The default is the region of the account in config.toml
    #[arg(long, value_parser = given::word)]
    region: Option<String>,
    /// What it is for. Files stay until you delete them. What jobs save goes at the bucket's date
    #[arg(long = "for", value_enum, value_name = "WHAT", default_value = "files")]
    use_for: For,
    /// The most that will lie in it, such as 50G. The caps count that until its real size is known
    #[arg(long, value_name = "SIZE", value_parser = size)]
    most: Option<u64>,
    #[command(flatten)]
    time: KeepFor,
    /// The project it belongs to
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    project: Option<String>,
    /// A label to find it by. Give the option again for another one
    #[arg(long = "label", value_name = "NAME=VALUE", value_parser = given::label)]
    labels: Vec<(String, String)>,
    /// Show what it would make and what that costs, and make nothing
    #[arg(long)]
    dry_run: bool,
    /// Make it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum For {
    Files,
    Saves,
}

#[derive(Debug, clap::Args)]
pub(crate) struct Copy {
    /// Where the files are: a path here, server:NAME:PATH, or bucket:NAME/FOLDER. PATH begins in the folder of the
    /// last push, without / or ~ in front
    #[arg(value_name = "FROM", value_parser = place)]
    from: Place,
    /// Where they go, written the same way. A place that is no bucket has to be new
    #[arg(value_name = "TO", value_parser = place)]
    to: Place,
    /// Replace files in the bucket that have the same names and other content
    #[arg(long)]
    replace: bool,
    /// Do it without a question, also when the server is a stranger's machine. It holds for this one copy
    #[arg(long)]
    yes: bool,
}

#[derive(Debug, clap::Args)]
pub(crate) struct Clean {
    /// Its name or its ID
    #[arg(value_name = "NAME|ID", value_parser = given::word)]
    name: String,
    /// A folder in it. Without one it is the whole bucket
    #[arg(default_value = "", hide_default_value = true)]
    folder: String,
    /// Only files that nobody has changed for so many days: 30d
    #[arg(long, value_name = "DAYS", value_parser = days)]
    older_than: Until,
    /// Show the files, and delete nothing
    #[arg(long)]
    dry_run: bool,
    /// Do it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

pub(crate) fn run(bucket: &Bucket, output: Output) -> Result<(), Refusal> {
    match bucket {
        Bucket::Make(its) => make_it(its, output),
        Bucket::Ls { ls, now } => {
            if *now {
                read_sizes(output)?;
            }
            kept::ls(What::Bucket, ls, output)
        }
        Bucket::Show { name, folder } => {
            let (engine, found) = kept::open(What::Bucket, name)?;
            let folder = folder.trim_matches('/');
            output.answer(&anyrig_actions::run(look(&engine, &found, folder))?)
        }
        Bucket::Copy(its) => copy_it(its, output),
        Bucket::Clean(its) => clean_it(its, output),
        Bucket::Keep(its) => kept::keep(What::Bucket, its, output),
        Bucket::Rm(its) => kept::rm(What::Bucket, its, output),
    }
}

fn make_it(its: &Make, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    opted_in(&config, output)?;
    let consent = match its.dry_run {
        true => None,
        false => Some(Consent::of(its.yes, output)?),
    };
    let engine = Engine::open(PROVIDERS, home, config)?;
    let wanted = WantedBucket {
        name: its.name.clone(),
        account: its.account.clone(),
        region: its.region.clone(),
        use_for: match its.use_for {
            For::Files => UseFor::Files,
            For::Saves => UseFor::Saves,
        },
        most: its.most,
        until: its.time.until(),
        project: its.project.clone(),
        labels: its.labels.clone(),
    };
    let (account, ask) = wanted.ask(&engine)?;
    let login = &engine.config.accounts[&account];
    let provider = engine.provider(&login.provider, &login.profile)?;
    anyrig_actions::run(async {
        let keeping = engine.keeping(&*provider);
        let Some(consent) = consent else {
            output.answer(&Kept::planned(keeping.quote(&ask).await?, &engine)?)?;
            if !output.json {
                output.note("this was a dry run, so nothing was made");
            }
            return Ok(());
        };
        let settled = engine.look_first(engine.login(&account)).await?;
        let mut agreed = None;
        if !output.json {
            for one in &settled {
                output.note(&one.text());
            }
            let plan = Kept::planned(keeping.quote(&ask).await?, &engine)?;
            output.print(&plan.text());
            consent.ask("Make it?", "nothing was made")?;
            agreed = Some(plan.per_month);
        }
        output.answer(&make(&engine, &keeping, &ask, agreed, settled).await?)
    })
}

/// Reads how large every open bucket is. One that does not answer keeps its last size, and the others go on.
fn read_sizes(output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    let engine = Engine::open(PROVIDERS, home, config)?;
    let open = engine.store.list(true)?.sound;
    for record in open {
        let is_bucket = record.kept().is_some_and(|kept| kept.what == What::Bucket);
        if !is_bucket || record.owner != engine.node {
            continue;
        }
        let read = anyrig_actions::kept::find::one(&engine, What::Bucket, record.id.as_str())
            .and_then(|found| anyrig_actions::run(look(&engine, &found, "")));
        if let Err(why) = read {
            let name = clean(&record.name);
            output.note(&format!(
                "the size of {name} could not be read: {}",
                why.message
            ));
        }
    }
    Ok(())
}

fn copy_it(its: &Copy, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    let consent = Consent::of(its.yes, output)?;
    let engine = Engine::open(PROVIDERS, home, config)?;
    if !its.yes
        && let Some(question) = before_copy(&engine, &its.from, &its.to)?
    {
        let by_hand = "the same command in a terminal, without --yes and --json";
        ask_for_strangers(&engine, &question, "nothing was copied", by_hand, output)?;
    }
    if matches!(its.to, Place::Bucket { .. }) {
        consent.ask(
            "Files in a bucket cost money each month until they are deleted. Copy them?",
            "nothing was copied",
        )?;
    }
    let asked = Arc::new(Asked::default());
    let has_a_reader = !output.json && io::stderr().is_terminal();
    let tell = |files: u64, size: u64| {
        if has_a_reader {
            output.note(&format!("{}, {} copied", files_text(files), bytes(size)));
        }
    };
    let copied = anyrig_actions::run(async {
        let told = asked.clone();
        signals::watch(output, move || {
            if told.ask() > 1 {
                return Some(Refusal::new(
                    Cause::Stopped,
                    "It was stopped at once, so a part of the copy can be left. Pieces of a large file in a bucket \
                     cost money until they are dropped",
                    "The next copy into this bucket drops them, and so does the next start of a server",
                ));
            }
            if !output.json {
                output.note("breaking the copy off. Press Ctrl+C again to stop at once");
            }
            None
        })?;
        copy(&engine, &its.from, &its.to, its.replace, &asked, &tell).await
    })?;
    output.answer(&copied)
}

fn clean_it(its: &Clean, output: Output) -> Result<(), Refusal> {
    let consent = match its.dry_run {
        true => None,
        false => Some(Consent::of(its.yes, output)?),
    };
    let (engine, found) = kept::open(What::Bucket, &its.name)?;
    let record = found.on_record()?;
    let price = record.kept().map(|kept| kept.per_gib_month);
    let price = price.ok_or_else(|| Refusal::internal("A bucket without its price"))?;
    let provider = engine.provider(&record.account.provider, &record.account.profile)?;
    let keeping = engine.keeping(&*provider);
    let folder = its.folder.trim_matches('/');
    let before = before(its.older_than, engine.now())?;
    let files = anyrig_actions::run(keeping.older_than(&record, folder, before))?;
    let mut cleaned = Cleaned {
        planned: true,
        id: record.id.clone(),
        name: record.name.clone(),
        prefix: folder.to_owned(),
        before,
        files: files.len() as u64,
        bytes: files
            .iter()
            .map(|one| one.bytes)
            .fold(0, u64::saturating_add),
        per_month: anyrig_types::money::Usd::ZERO,
    };
    cleaned.per_month = remove::per_month(price, cleaned.bytes)?;
    let Some(consent) = consent.filter(|_| !files.is_empty()) else {
        return output.answer(&cleaned);
    };
    if !output.json {
        for one in files.iter().take(NAMES) {
            output.print(&format!("{}  {}", clean(&one.key), bytes(one.bytes)));
        }
        if files.len() > NAMES {
            output.print(&format!("and {} more", files.len() - NAMES));
        }
        output.print(&cleaned.text());
        consent.ask("Delete these files?", "nothing was deleted")?;
    }
    let (deleted, size) = anyrig_actions::run(keeping.delete_files(&record, folder, &files))?;
    cleaned.planned = false;
    (cleaned.files, cleaned.bytes) = (deleted, size);
    cleaned.per_month = remove::per_month(price, size)?;
    output.answer(&cleaned)
}

/// The moment so many days ago.
fn before(older_than: Until, now: Timestamp) -> Result<Timestamp, Refusal> {
    let ahead = older_than.moment(now)?.duration_since(now);
    now.checked_sub(ahead)
        .map_err(|_| Refusal::new(Cause::Usage, "That is too long ago", "Give fewer days"))
}
