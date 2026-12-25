//! `anyrig jobs saves` and `anyrig jobs fetch`: what is kept of a job's work, and bringing it here by hand.

use std::{env, path::PathBuf};

use anyrig_actions::given;
use anyrig_jobs::{FetchedSave, Job, Jobs, Save, SavePlan, Which};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::{bytes, clean, count},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::jobs::{asked, engine, times},
    copying::size,
    output::{Answer, Output},
    table::table,
};

#[derive(Debug, clap::Args)]
pub(super) struct Fetch {
    /// The job, by its ID or by how that begins
    #[arg(value_name = "JOB", value_parser = given::word)]
    job: String,
    /// The save with this number. Without it, it is the newest whole one. See them: anyrig jobs saves <job>
    #[arg(long, value_name = "NUMBER")]
    number: Option<u64>,
    /// Bring what --results-to sent to its bucket: the output, the exit code and the files of --pull
    #[arg(long, conflicts_with = "number")]
    results: bool,
    /// The new folder here. The default is one with the job's ID, in the folder that you are in
    #[arg(long, value_name = "LOCAL")]
    into: Option<PathBuf>,
}

/// The saves of a job as they are known here, the newest first.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct SaveList {
    pub(crate) job: String,
    pub(crate) saves: Vec<Kept>,
    /// When their bucket deletes them. Nothing for saves on this computer.
    #[schemars(with = "Option<String>")]
    pub(crate) kept_until: Option<Timestamp>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Kept {
    #[serde(flatten)]
    pub(crate) save: Save,
    /// Whether the job can go on from it.
    pub(crate) is_whole: bool,
    /// The bucket's name. Nothing for one on this computer.
    pub(crate) bucket: Option<String>,
}

impl SaveList {
    pub(super) fn of(jobs: &Jobs<'_>, id: &RecordId) -> Result<Self, Refusal> {
        let job = jobs.get(id)?;
        let all = jobs.saves(id)?.into_iter();
        Ok(Self {
            job: id.to_string(),
            saves: all.map(|save| Kept::of(save, &job)).collect(),
            kept_until: jobs.saves_kept_until(&job)?,
        })
    }
}

impl Kept {
    fn of(save: Save, job: &Job) -> Self {
        let bucket = match save.place.as_str() {
            "here" => None,
            "r" => job.results.as_ref().map(|its| &its.bucket),
            _ => job.save.as_ref().and_then(SavePlan::bucket),
        };
        Self {
            is_whole: save.is_whole(),
            bucket: bucket.map(|bucket| bucket.name.clone()),
            save,
        }
    }

    fn row(&self) -> [String; 5] {
        let save = &self.save;
        let place = match &self.bucket {
            Some(bucket) => format!("bucket {bucket}"),
            None => "here".to_owned(),
        };
        [
            if save.place == "r" {
                "results".to_owned()
            } else {
                save.number.to_string()
            },
            bytes(save.bytes),
            times().whole(save.made_at),
            place,
            match (self.is_whole, save.state.as_str()) {
                (true, "changed") => "whole, and written to meanwhile".to_owned(),
                (true, _) => "whole".to_owned(),
                (false, why) => format!("not whole: {why}"),
            },
        ]
    }
}

pub(super) fn fetch(fetch: &Fetch, output: Output) -> Result<(), Refusal> {
    let engine = engine()?;
    let jobs = Jobs::of(&engine);
    let job = jobs.find(&fetch.job)?;
    let (which, name) = match (fetch.results, fetch.number) {
        (true, _) => (Which::Results, "results"),
        (false, Some(number)) => (Which::Number(number), "saved"),
        (false, None) => (Which::Newest, "saved"),
    };
    let into = match &fetch.into {
        Some(into) => into.clone(),
        None => here()?.join(format!("{}-{name}", job.id)),
    };
    let tell = |files: u64, size: u64| {
        if output.has_a_reader() {
            output.note(&format!(
                "{}, {} brought here",
                count(usize::try_from(files).unwrap_or(usize::MAX), "piece"),
                bytes(size)
            ));
        }
    };
    let fetched = asked(output, async |asked| {
        jobs.fetch_save(&job, which, &into, asked, &tell).await
    })?;
    output.answer(&fetched)
}

fn here() -> Result<PathBuf, Refusal> {
    env::current_dir().map_err(|e| {
        Refusal::new(
            Cause::Usage,
            format!("The folder that you are in cannot be read: {e}"),
            "Name a new folder with --into",
        )
    })
}

impl Answer for SaveList {
    fn text(&self) -> String {
        if self.saves.is_empty() {
            return format!("Nothing of job {} is saved\n", self.job);
        }
        let columns = [
            ("Number", false),
            ("Size", true),
            ("Made", false),
            ("Where", false),
            ("State", false),
        ];
        let rows: Vec<_> = self.saves.iter().map(Kept::row).collect();
        let mut text = table(columns, &rows);
        if let Some(until) = self.kept_until {
            text += &format!("\nIts bucket keeps them until {}\n", times().whole(until));
        }
        if self.saves.iter().any(|one| one.is_whole) {
            text += &format!("\nBring one here: anyrig jobs fetch {}\n", self.job);
        }
        text
    }
}

impl Answer for FetchedSave {
    fn text(&self) -> String {
        let mut text = format!(
            "{} are in {}\n",
            size(self.files, self.bytes),
            clean(&self.to)
        );
        for path in &self.left_out {
            text += &format!("Left out: {}\n", clean(path));
        }
        text
    }
}
