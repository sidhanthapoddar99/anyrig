//! What a person says about a command that is to go on without them, for `anyrig exec --background` and for
//! `anyrig jobs start`.

use std::{collections::BTreeSet, env, ffi::OsString, path::PathBuf};

use anyrig_actions::given;
use anyrig_jobs::{Begin, Jobs, SAVE_EVERY, SAVE_MOST, SavePlan, SaveTo};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::span,
};
use jiff::SignedDuration;

const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, clap::Args)]
pub(crate) struct Leave {
    /// A folder or a file of the server that comes here once the job has ended. Without / or ~ in front it is in
    /// the job's folder. Give the option again for another one
    #[arg(long = "pull", value_name = "REMOTE", value_parser = given::word)]
    pulls: Vec<String>,
    /// The folder here that they come into. The default is the one you are in
    #[arg(long, value_name = "LOCAL", requires = "pulls")]
    into: Option<PathBuf>,
    /// End the server once the job has ended and all of it is here. While something is not, the server stays
    /// until its own end
    #[arg(long)]
    end: bool,
    /// A folder or a file in the job's folder that is saved while it runs, so that it can go on elsewhere. The
    /// job finds the number of the save that it goes on from in ANYRIG_SAVED, and 0 the first time
    #[arg(long = "save", value_name = "REMOTE", value_parser = given::word)]
    saves: Vec<String>,
    /// How often. A provider that warns before it takes a server back starts one more save
    #[arg(long, value_name = "TIME", value_parser = given::time, requires = "saves")]
    save_every: Option<SignedDuration>,
    /// Where the saves go: here, which only works while this computer is on, or the name of a bucket, which works
    /// without it. Make one with anyrig bucket make <name> --for saves. No login goes to the server for that
    #[arg(long, value_name = "WHERE", value_parser = given::word, requires = "saves")]
    save_to: Option<String>,
    /// The most that one save may hold, such as 50G
    #[arg(long, value_name = "SIZE", value_parser = size, requires = "saves")]
    save_most: Option<u64>,
    /// A bucket that gets the output, the code and what --pull names once the job has ended, also while this computer
    /// is off. Make one with anyrig bucket make <name> --for saves
    #[arg(long, value_name = "BUCKET", value_parser = given::word)]
    results_to: Option<String>,
}

impl Leave {
    /// The same refusal, and when a limit on the cost is the reason, what the saves have to do with that. Nobody sees
    /// from the price of a server that they can cost more than it.
    pub(super) fn has_no_room(&self, why: Refusal) -> Refusal {
        let to_a_bucket = self.save_to.is_some() || self.results_to.is_some();
        if why.cause != Cause::CapReached || !to_a_bucket {
            return why;
        }
        let fix = format!(
            "{}. What the saves can send to a bucket in another region counts too: a smaller --save-most, a longer \
             --save-every, or a bucket where the server runs",
            why.fix.trim_end_matches('.')
        );
        Refusal { fix, ..why }
    }

    /// Whether anything of it was given.
    pub(crate) fn is_given(&self) -> bool {
        self.end || !self.pulls.is_empty() || !self.saves.is_empty() || self.results_to.is_some()
    }

    /// What becomes of the work and of the output, for a person who has to agree to it.
    pub(super) fn says(&self, begin: &Begin) -> Vec<(&'static str, String)> {
        let mut lines = Vec::new();
        if let Some(plan) = &begin.save {
            let to = plan.bucket().map_or_else(
                || "this computer, while it is on".to_owned(),
                |bucket| format!("bucket {}", bucket.name),
            );
            lines.push((
                "Saves",
                format!(
                    "{} every {} to {to}. Files that may hold secrets, such as .env, are left out",
                    plan.paths.join(", "),
                    span(plan.every)
                ),
            ));
        }
        for (from, to) in &begin.pulls {
            lines.push((
                "Comes back",
                format!("{from} to {to}, once the job has ended"),
            ));
        }
        lines.push((
            "Its output",
            match &begin.results_to {
                Some(bucket) => format!("goes to bucket {} once the job has ended", bucket.name),
                None => "comes here while this computer is on. What is not here when the server ends is lost, unless \
                         --results-to names a bucket"
                    .to_owned(),
            },
        ));
        if self.end {
            lines.push((
                "Ends early",
                "once the job has ended and all of it is here".to_owned(),
            ));
        }
        lines
    }

    /// The job as it was asked for. A place here that is taken is refused now, because the job would find that
    /// out only at its end.
    pub(crate) fn begin(
        &self,
        jobs: &Jobs<'_>,
        command: &[OsString],
        folder: Option<&OsString>,
    ) -> Result<Begin, Refusal> {
        let folder = folder.map(|folder| {
            let folder = folder.to_str().map(str::to_owned);
            folder.ok_or_else(|| usage("The folder is no plain text"))
        });
        let least = SignedDuration::from_mins(1);
        if self.save_every.is_some_and(|every| every < least) {
            return Err(usage("A save every minute is the most that is done"));
        }
        let to = match self.save_to.as_deref() {
            None | Some("here") => SaveTo::Here,
            Some(bucket) => SaveTo::Bucket(jobs.bucket(bucket)?),
        };
        let results_to = self.results_to.as_deref();
        let results_to = results_to.map(|bucket| jobs.bucket(bucket)).transpose()?;
        let save = (!self.saves.is_empty()).then(|| SavePlan {
            paths: self.saves.clone(),
            every: self.save_every.unwrap_or(SAVE_EVERY),
            to,
            most_bytes: self.save_most.unwrap_or(SAVE_MOST),
        });
        Ok(Begin {
            command: command.to_vec(),
            folder: folder.transpose()?,
            pulls: self.pulls()?,
            ends_server: self.end,
            save,
            results_to,
            ..Begin::default()
        })
    }

    fn pulls(&self) -> Result<Vec<(String, String)>, Refusal> {
        if self.pulls.is_empty() {
            return Ok(Vec::new());
        }
        let here = env::current_dir()
            .map_err(|e| usage(&format!("The folder that you are in cannot be read: {e}")))?;
        let into = self
            .into
            .as_ref()
            .map_or(here.clone(), |into| here.join(into));
        let into = into.canonicalize().map_err(|e| {
            usage(&format!(
                "The folder {} cannot be used: {e}",
                into.display()
            ))
        })?;
        let mut names = BTreeSet::new();
        let mut all = Vec::new();
        for from in &self.pulls {
            let name = from
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default();
            if matches!(name, "" | "." | ".." | "~") {
                return Err(usage(&format!("{from} has no name that it could get here")));
            }
            let to = into.join(name);
            if !names.insert(name) || to.symlink_metadata().is_ok() {
                return Err(Refusal::new(
                    Cause::InTheWay,
                    format!("{} is taken, and nothing is written over", to.display()),
                    "Name another folder with --into",
                ));
            }
            let to = to
                .to_str()
                .ok_or_else(|| usage("The folder here is no plain text"))?;
            all.push((from.clone(), to.to_owned()));
        }
        Ok(all)
    }
}

/// A size such as 50G.
fn size(text: &str) -> Result<u64, String> {
    let wrong = || "write it in gibibytes, such as 50G".to_owned();
    let number = text.strip_suffix(['G', 'g']).ok_or_else(wrong)?;
    let number: u64 = number.parse().map_err(|_| wrong())?;
    // One place in a bucket holds up to 9999 pieces.
    if !(1..=2000).contains(&number) {
        return Err("it can be from 1G to 2000G".to_owned());
    }
    Ok(number * GIB)
}

fn usage(why: &str) -> Refusal {
    Refusal::new(
        Cause::Usage,
        why,
        "See how it is written: anyrig jobs start --help",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_never_guessed() {
        assert_eq!(size("50G"), Ok(50 * GIB));
        for wrong in ["", "50", "0G", "-1G", "50M", "1.5G", "9999G"] {
            assert!(size(wrong).is_err(), "{wrong}");
        }
    }
}
