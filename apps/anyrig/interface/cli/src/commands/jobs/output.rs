//! `anyrig jobs output`: what a job prints, byte for byte.

use std::{
    fs::File,
    io::{self, Write},
    os::fd::AsFd,
};

use anyrig_actions::given;
use anyrig_base::home::Home;
use anyrig_jobs::{JobShown, Jobs};
use anyrig_types::cause::{Cause, Refusal};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::{WAYS, jobs::asked},
    output::{Answer, Output},
};

#[derive(Debug, clap::Args)]
pub(super) struct Show {
    /// The job, by its ID or by how that begins
    #[arg(value_name = "JOB", value_parser = given::word)]
    job: String,
    /// Stay until the job has ended. Ctrl+C ends only the looking
    #[arg(long, conflicts_with = "json")]
    follow: bool,
    /// What it printed as errors, and not its output
    #[arg(long)]
    errors: bool,
    /// Leave out this many bytes first. The last answer said how many there were
    #[arg(
        long,
        value_name = "BYTES",
        default_value_t = 0,
        hide_default_value = true
    )]
    from: u64,
}

/// Where the output of a job stands here. With `--json` the output itself is not in the answer, because it can be
/// gigabytes, and no text.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Printed {
    pub(crate) job: JobShown,
    /// How many bytes of that stream are here.
    pub(crate) bytes: u64,
}

pub(super) fn run(show: &Show, output: Output) -> Result<(), Refusal> {
    let jobs = Jobs::open(WAYS, Home::open()?)?;
    let id = jobs.find(&show.job)?.id;
    let mut to: Box<dyn Write> = if output.json {
        Box::new(io::sink())
    } else {
        // The stream itself, because Rust's own one waits for the end of each line.
        let stream = io::stdout().as_fd().try_clone_to_owned();
        let stream = stream.map_err(|e| Refusal::internal(format!("No output: {e}")))?;
        Box::new(File::from(stream))
    };
    let (job, bytes) = asked(output, async |asked| {
        jobs.show_output(&id, show.errors, show.from, show.follow, &mut *to, asked)
            .await
    })?;
    if output.json {
        return output.answer(&Printed {
            job: jobs.show(&id)?,
            bytes,
        });
    }
    if let Some(why) = &job.no_room {
        output.note(&format!("not all of it is here: {why}"));
    }
    // What stands here may be older than what the server has.
    if let Some(why) = job.problem.filter(|why| why.cause != Cause::Busy) {
        output.note(&format!("this is what is here. {}", why.message));
    }
    Ok(())
}

impl Answer for Printed {
    fn text(&self) -> String {
        String::new()
    }
}
