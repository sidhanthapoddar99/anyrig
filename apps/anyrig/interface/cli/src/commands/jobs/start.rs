//! `anyrig jobs start`: rents a server, copies a folder there, and leaves a command running on it. Nobody has to
//! stay, and one most and one longest time hold for everything that it starts.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyrig_access::Picked;
use anyrig_actions::{
    given, oneshot,
    start::{Rental, Rented, STOPPING, cut_off},
};
use anyrig_jobs::{Again, Begin, Jobs, no_job_there};
use anyrig_lifecycle::{Request, Stop};
use anyrig_provider_contract::link::Identity;
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    server::Account,
    words::{cost, span},
};
use jiff::SignedDuration;

use crate::{
    commands::{PROVIDERS, jobs::JobStarted, jobs::leave::Leave},
    copying::size,
    output::Output,
    renting::{Kind, Renting, Then},
    signals,
    table::facts,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Start {
    #[command(flatten)]
    kind: Kind,
    /// A folder here that goes to the server first. No .env file goes. The job runs in it
    #[arg(long, value_name = "LOCAL")]
    push: Option<PathBuf>,
    /// The folder on the server to run it in
    #[arg(long, value_name = "DIR", conflicts_with = "push")]
    cwd: Option<OsString>,
    #[command(flatten)]
    leave: Leave,
    /// Go on with another server when the provider takes this one back, or when it reaches its own end. The command
    /// then runs again there, from its last save, and without --save from the beginning. All servers have ended this
    /// long after now, and together they cost no more than --max-usd. It goes on only when somebody saw the job run
    /// until its server went: this computer, or the bucket of --save-to
    #[arg(long, value_name = "TIME", value_parser = given::time, requires = "max_usd")]
    within: Option<SignedDuration>,
    /// Show what it would start and what that costs, and start nothing
    #[arg(long)]
    dry_run: bool,
    /// Start it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
    /// The program and its arguments, behind two dashes. No shell reads them
    #[arg(last = true, required = true, value_name = "COMMAND")]
    command: Vec<OsString>,
}

pub(super) fn run(start: &Start, output: Output) -> Result<(), Refusal> {
    let then = || Then::of(start.dry_run, start.yes, output);
    let (mut renting, then) = start.kind.opens(None, None, output, then)?;
    if renting.provider.identity() == Identity::ByProvider {
        let title = (PROVIDERS.title)(renting.provider.name());
        return Err(no_job_there(&format!("A server at {title}")));
    }
    let jobs = Jobs::of(&renting.engine);
    let picked = start.push.as_deref().map(Picked::of).transpose()?;
    let mut begin = start
        .leave
        .begin(&jobs, &start.command, start.cwd.as_ref())?;
    begin.sends = start.push.as_deref().map(sent).transpose()?;
    // Everything that could be wrong is looked at before anybody pays for a server.
    jobs.check(&begin)?;
    let ends = jobs.now() + start.within.unwrap_or_default().max(renting.request.time);
    anyrig_actions::run(jobs.check_buckets(&begin, Some(ends)))?;
    let more = start.more(&renting.request, &begin, picked.as_ref())?;
    let Then::Start(consent) = then else {
        output.answer(&anyrig_actions::run(renting.plan())?)?;
        if !output.json {
            output.print(&more);
            output.note("this was a dry run, so nothing was started");
        }
        return Ok(());
    };
    if let Some(folder) = &start.push {
        renting.may_take(folder, consent)?;
    }
    // Until the job is written down, a start whose program dies ends the server.
    let hold = oneshot::begin(&renting.engine)?;
    renting.request.job = Some(hold.id.clone());
    let done = anyrig_actions::run(async {
        let show = |text: &str| output.print(text);
        let agreed = renting.agree(consent, output, show, &more).await?;
        let stop = Arc::new(Stop::default());
        let told = stop.clone();
        signals::watch(output, move || interrupted(&told, output))?;
        let started = renting.start(&agreed, &stop, output).await?;
        let [record] = started.started.servers.as_slice() else {
            return Err(Refusal::internal("A job has one server"));
        };
        let record = record.clone();
        let (account, engine) = (&renting.account, &renting.engine);
        let rental = Rental::done(started.started, None, account, agreed.settled, engine)?;
        let Rental::One(rented) = rental.fell_back(started.fell_back) else {
            return Err(Refusal::internal("A job has one server"));
        };
        let jobs = Jobs::of(engine);
        begin.again = start.again(&renting, &rented, &record.account)?;
        if !output.json {
            output.note("leaving the job there");
        }
        let job = match jobs.begin(&record, &begin).await {
            Ok(job) => job,
            Err(why) => return Err(unbegun(&jobs, &record, why).await),
        };
        Ok((*rented, job.id))
    });
    oneshot::is_over(&renting.engine, hold);
    let (rented, id) = done?;
    let jobs = Jobs::of(&renting.engine);
    jobs.watch();
    output.answer(&JobStarted {
        server: Some(rented),
        job: jobs.show(&id)?,
    })
}

/// The server was for this job alone, so it ends when the job certainly never began there. While nobody can tell that,
/// it stays, and the job with it.
async fn unbegun(jobs: &Jobs<'_>, record: &Record, why: Refusal) -> Refusal {
    let id = &record.id;
    let said = why.message.trim_end_matches('.').to_owned();
    if Jobs::may_run(&why) {
        jobs.watch();
        return Refusal {
            message: format!("{said}. The server {id} runs on until its own end"),
            ..why
        };
    }
    match jobs.end_server(record).await {
        Ok(()) => Refusal {
            message: format!("{said}. Its server is ended"),
            ..why
        },
        Err(end) => Refusal {
            message: format!("{said}. Ending its server failed too: {}", end.message),
            fix: format!("End it now: anyrig down {id}"),
            ..why
        },
    }
}

/// The first time, the start ends what it has started. The second time, the program ends where it stands.
fn interrupted(stop: &Stop, output: Output) -> Option<Refusal> {
    if stop.ask() {
        if !output.json {
            output.note(STOPPING);
        }
        return None;
    }
    Some(cut_off(stop.servers()))
}

impl Start {
    /// What a person agrees to beside the first server.
    fn more(
        &self,
        request: &Request,
        begin: &Begin,
        picked: Option<&Picked>,
    ) -> Result<String, Refusal> {
        let words: Vec<_> = begin
            .command
            .iter()
            .map(|one| one.to_string_lossy())
            .collect();
        let mut lines = vec![("The job runs", words.join(" "))];
        if let Some(picked) = picked {
            let (files, bytes) = picked.size();
            let from = picked.from();
            let from = from.to_string_lossy();
            lines.push((
                "First",
                format!("{} go there from {from}", size(files, bytes)),
            ));
        }
        lines.extend(self.leave.says(begin));
        lines.push(match (self.within, request.max_usd) {
            (Some(within), Some(_)) if within < request.time => {
                return Err(Refusal::new(
                    Cause::Usage,
                    "The first server would run longer than --within",
                    "Give a shorter --for, or a longer --within",
                ));
            }
            (Some(within), Some(max_usd)) => {
                let again = match begin.save {
                    Some(_) => "from its last save",
                    None => "from the beginning, because nothing of its work is saved",
                };
                (
                    "Goes on",
                    format!(
                        "with another server when this one is taken back or reaches its end. The command then runs \
                         again, {again}. One server at a time, for no more than {} together and no longer than {}",
                        cost(max_usd),
                        span(within)
                    ),
                )
            }
            _ => (
                "Goes on",
                "no. When its server is taken back or reaches its end, the job ends too. With --within and --max-usd \
                 it goes on with another one"
                    .to_owned(),
            ),
        });
        if self.within.is_some()
            && begin
                .save
                .as_ref()
                .is_none_or(|plan| plan.bucket().is_none())
        {
            lines.push((
                "While this computer is off",
                "nobody sees whether the job still runs. When its server goes then, it does not go on. With --save-to \
                 and a bucket it does"
                    .to_owned(),
            ));
        }
        Ok(format!("\n{}", facts(&lines)))
    }

    fn again(
        &self,
        renting: &Renting,
        rented: &Rented,
        account: &Account,
    ) -> Result<Option<Again>, Refusal> {
        let request = &renting.request;
        let (Some(within), Some(max_usd)) = (self.within, request.max_usd) else {
            return Ok(None);
        };
        let until = renting.engine.now().checked_add(within).map_err(|_| {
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
            paid: renting.how,
            from: request.from.clone(),
            time: request.time,
            max_usd,
            until,
            next_try: None,
            next: None,
            failed: 0,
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
