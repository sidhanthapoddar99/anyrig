//! `anyrig jobs start`: rents a server, copies a folder there, and leaves a command running on it. Nobody has to
//! stay, and one most and one longest time hold for everything that it starts.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use anyrig_actions::{given, start::Rented};
use anyrig_base::home::Home;
use anyrig_jobs::{Again, Jobs, Paid};
use anyrig_lifecycle::Request;
use anyrig_types::{
    cause::{Cause, Refusal},
    words::{cost, span},
};
use jiff::SignedDuration;

use crate::{
    commands::{
        WAYS,
        jobs::{JobStarted, leave::Leave},
        up::{How, Up, rent},
    },
    output::Output,
    table::facts,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Start {
    #[command(flatten)]
    up: Up,
    /// A folder here that goes to the server first. No .env file goes. The job runs in it
    #[arg(long, value_name = "LOCAL")]
    push: Option<PathBuf>,
    /// The folder on the server to run it in
    #[arg(long, value_name = "DIR")]
    cwd: Option<OsString>,
    #[command(flatten)]
    leave: Leave,
    /// Go on with another server when the provider takes this one back, or when it reaches its own end. All of
    /// them have ended this long after now, and all of them together cost no more than --max-usd. A spot server
    /// counts there with its price on demand. The job goes on from its last save, and without --save it begins
    /// again. It goes on only when somebody saw it run until its server went: this computer, or the bucket of
    /// --save-to
    #[arg(long, value_name = "TIME", value_parser = given::time, requires = "max_usd")]
    within: Option<SignedDuration>,
    /// The program and its arguments, behind two dashes. No shell reads them
    #[arg(last = true, required = true, value_name = "COMMAND")]
    command: Vec<OsString>,
}

pub(super) fn run(start: &Start, output: Output) -> Result<(), Refusal> {
    let jobs = Jobs::open(WAYS, Home::open()?)?;
    let mut begin = start.leave.begin(&start.command, start.cwd.as_ref())?;
    begin.sends = start.push.as_deref().map(sent).transpose()?;
    // Before anybody pays for a server.
    jobs.check(&begin)?;
    let more = |request: &Request, provider: &str| {
        let its_buckets = jobs.check_buckets(provider, &request.profile, &begin);
        anyrig_actions::run(its_buckets)?;
        start.more(request)
    };
    let Some(got) = rent(
        &start.up,
        "Start it, and leave the job there?",
        &more,
        output,
    )?
    else {
        return Ok(());
    };
    begin.again = start.again(&jobs, &got.request, &got.rented, &got.record.account)?;
    let began = anyrig_actions::run(jobs.begin(&got.record, &begin));
    let job = began.map_err(|why| {
        let id = &got.record.id;
        let said = why.message.trim_end_matches('.');
        // The server was for this job alone. While nobody can tell whether the job began, it stays.
        let ended = (start.leave.end && !Jobs::may_run(&why))
            .then(|| anyrig_actions::run(jobs.end_server(&got.record)));
        match ended {
            Some(Ok(())) => Refusal {
                message: format!("{said}. Its server is ended"),
                ..why
            },
            Some(Err(end)) => Refusal {
                message: format!("{said}. Ending its server failed too: {}", end.message),
                fix: format!("End it now: anyrig down {id}"),
                ..why
            },
            None => Refusal {
                message: format!("{said}. The server {id} runs on until its own end"),
                ..why
            },
        }
    })?;
    output.answer(&JobStarted {
        server: Some(got.rented),
        job: jobs.show(&job.id)?,
    })
}

impl Start {
    /// What a person agrees to beside the first server.
    fn more(&self, request: &Request) -> Result<String, Refusal> {
        let mut lines = Vec::new();
        if let (Some(within), Some(max_usd)) = (self.within, self.up.max_usd) {
            if within < request.time {
                return Err(Refusal::new(
                    Cause::Usage,
                    "The first server would run longer than --within",
                    "Give a shorter --for, or a longer --within",
                ));
            }
            lines.push((
                "Goes on",
                format!(
                    "with another server when this one is taken back or reaches its end, one at a time, for no \
                     more than {} together and no longer than {}",
                    cost(max_usd),
                    span(within)
                ),
            ));
            if !self.leave.saves_work() {
                lines.push((
                    "Without --save",
                    "nothing of the work is kept, so it begins again on each server".to_owned(),
                ));
            }
            if !self.leave.saves_to_a_bucket() {
                lines.push((
                    "While this computer is off",
                    "nobody sees whether the job still runs. When its server goes then, it does not go on. With \
                     --save-to and a bucket it does"
                        .to_owned(),
                ));
            }
        }
        if self.leave.end {
            lines.push((
                "Ends early",
                "once the job has ended and all of it is here".to_owned(),
            ));
        }
        Ok(facts(&lines))
    }

    fn again(
        &self,
        jobs: &Jobs,
        request: &Request,
        rented: &Rented,
        account: &anyrig_types::server::Account,
    ) -> Result<Option<Again>, Refusal> {
        let (Some(within), Some(max_usd)) = (self.within, self.up.max_usd) else {
            return Ok(None);
        };
        let until = jobs.now().checked_add(within).map_err(|_| {
            Refusal::new(Cause::Usage, "--within is too long", "Give a shorter one")
        })?;
        Ok(Some(Again {
            name: rented.name.clone(),
            description: request.description.clone(),
            project: request.project.clone(),
            project_file: rented.project_file.clone(),
            labels: request.labels.clone(),
            account: account.clone(),
            server_type: request.server_type.clone(),
            region: request.region.clone(),
            paid: match self.up.capacity {
                How::OnDemand => Paid::OnDemand,
                How::Spot => Paid::Spot,
                How::Any => Paid::Any,
            },
            time: request.time,
            max_usd,
            until,
            next_try: None,
            next: None,
        }))
    }
}

/// The real path, because the job may begin again from another folder.
fn sent(path: &Path) -> Result<String, Refusal> {
    let wrong = |why: String| Refusal::new(Cause::NoFolder, why, "Name a folder that is here");
    let real = path
        .canonicalize()
        .map_err(|e| wrong(format!("{} cannot be read: {e}", path.display())))?;
    let text = real.to_str().map(str::to_owned);
    text.ok_or_else(|| wrong(format!("{} is no plain text", path.display())))
}
