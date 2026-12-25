//! `anyrig run`: one command on a server of its own, which is started for it and ended after it.

use std::{
    ffi::OsString,
    io::IsTerminal,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyrig_access::Picked;
use anyrig_actions::{
    oneshot::{self, Finished, OneShot, STOPPING, Stage, Work},
    start::{Rental, Rented, cut_off},
    strangers,
};
use anyrig_base::stop::Asked;
use anyrig_lifecycle::Stop;
use anyrig_types::{
    cause::Refusal,
    money::Usd,
    words::{clean, cost},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    ask::Consent,
    commands::{
        exec::{Executed, about, ends},
        pull::Fetched,
        push::Sent,
    },
    copying::{Line, size},
    output::{Answer, Output},
    renting::{Agreed, Kind, Renting, Then},
    signals,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Run {
    #[command(flatten)]
    kind: Kind,
    /// Copy this folder or file to the server first. The command then runs in that folder there
    #[arg(long, value_name = "LOCAL")]
    push: Option<PathBuf>,
    /// Bring this folder or file back once the command has ended, also when it failed. Without / or ~ in front
    /// it is in the pushed folder. Give the option again for another one
    #[arg(long = "pull", value_name = "REMOTE")]
    pulls: Vec<OsString>,
    /// The folder on this computer where that lands, under the name that it has on the server. The default is
    /// the folder that you are in
    #[arg(long, value_name = "LOCAL", requires = "pulls")]
    into: Option<PathBuf>,
    /// The folder on the server to run it in, when it is not the pushed one
    #[arg(long, value_name = "DIR")]
    cwd: Option<OsString>,
    /// Keep what the server does while the command runs, once a second: CPU, memory, disks, network and GPUs. See
    /// it with anyrig samples
    #[arg(long)]
    sample: bool,
    /// Leave the server up until its own end, whatever comes of the command
    #[arg(long)]
    keep: bool,
    /// Show what it would start and what that costs, and start nothing
    #[arg(long)]
    dry_run: bool,
    /// Start it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
    /// The program and its arguments, behind two dashes. They arrive exactly as given, and no shell reads
    /// them. For a pipe or a variable of the server, run one: -- sh -c 'ls | wc -l'
    #[arg(last = true, required = true, value_name = "COMMAND")]
    command: Vec<OsString>,
}

/// A command that ran on a server of its own, or that would.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Job {
    /// The server, as `anyrig up` answers. For a dry run the rest here is empty.
    pub(crate) server: Rented,
    /// What went to it, as `anyrig push` answers.
    pub(crate) pushed: Option<Sent>,
    /// The command, as `anyrig exec` answers.
    pub(crate) ran: Option<Executed>,
    /// What came back, as `anyrig pull` answers.
    pub(crate) pulled: Vec<Fetched>,
    /// What was to come back and was not there, after a command that failed.
    pub(crate) not_there: Vec<String>,
    /// When the server ends by itself that was to stay up. Nothing once its provider says that it is gone.
    #[schemars(with = "Option<String>")]
    pub(crate) runs_until: Option<Timestamp>,
    /// What the server cost. Nothing while it runs, or when that cannot be told.
    pub(crate) cost: Option<Usd>,
}

/// Gives the code that the command ended with.
pub(crate) fn run(run: &Run, output: Output) -> Result<u8, Refusal> {
    // Everything on this computer that could be wrong is looked at before a server costs anything.
    let work = run.work()?;
    let then = || Then::of(run.dry_run, run.yes, output);
    let (mut renting, then) = run.kind.opens(None, None, output, then)?;
    // The output is for the command alone.
    let show = |text: &str| output.beside(text);
    let Then::Start(consent) = then else {
        let plan = anyrig_actions::run(renting.plan())?.1;
        if output.json {
            output.answer(&Job::planned(one(plan)?))?;
        } else {
            output.print(&(plan.text() + &work_text(&work)));
            output.note("this was a dry run, so nothing was started");
        }
        return Ok(0);
    };
    if let Some(folder) = &run.push {
        may_go_there(&renting, folder, consent)?;
    }
    let at_work = match run.keep {
        true => None,
        false => Some(oneshot::begin(&renting.engine)?),
    };
    renting.request.job = at_work.as_ref().map(|job| job.id.clone());
    let done = anyrig_actions::run(async {
        let more = work_text(&work);
        let agreed = renting.agree(consent, output, show, &more).await?;
        at(&renting, agreed, &work, output).await
    });
    if let Some(job) = at_work {
        oneshot::is_over(&renting.engine, job);
    }
    done
}

/// Asks before the folder goes to a stranger's machine. It comes before anything is started, because a server that
/// may not get its files costs money for nothing.
fn may_go_there(renting: &Renting, folder: &Path, consent: Consent) -> Result<(), Refusal> {
    let engine = &renting.engine;
    let login = engine.login(&renting.account);
    let Some(question) = engine.before_copy(login, folder)? else {
        return Ok(());
    };
    let otherwise = "nothing was started";
    if consent == Consent::Given {
        let by_hand = "the same command in a terminal, without --yes and --json";
        return Err(strangers::nobody_agreed(otherwise, by_hand));
    }
    consent.ask(&question.text, otherwise)?;
    engine.agreed(&question)
}

/// Starts the server and does the work on it.
async fn at(renting: &Renting, agreed: Agreed, work: &Work, output: Output) -> Result<u8, Refusal> {
    let engine = &renting.engine;
    let (stop, asked) = (Arc::new(Stop::default()), Arc::new(Asked::default()));
    let told = (stop.clone(), asked.clone());
    signals::watch(output, move || {
        told.0.ask();
        if told.1.ask() == 1 {
            if !output.json {
                output.note(STOPPING);
            }
            return None;
        }
        Some(cut_off(told.0.servers()))
    })?;
    let started = renting.start(&agreed, &stop, output).await?;
    let [record] = started.servers.as_slice() else {
        return Err(Refusal::internal("A job has one server"));
    };
    let (id, name) = (record.id.clone(), clean(&record.name));
    let rental = Rental::done(started, None, &renting.account, agreed.settled, engine)?;
    let has_a_reader = !output.json && std::io::stderr().is_terminal();
    let line = Line::default();
    let hears = |stage: Stage<'_>| {
        line.ends(&asked);
        if let Stage::Pushing(progress) | Stage::Pulling(_, progress) = stage {
            line.begins(progress);
        }
        if !output.json {
            output.note(&said(&stage, &name));
        }
    };
    let job = OneShot {
        engine,
        provider: &*renting.provider,
        work,
        asked: &asked,
        hears: &hears,
    };
    let done = line.shows(job.finish(&id, ends(output)), &asked, has_a_reader);
    let done = done.await?;
    line.ends(&asked);
    let code = done.ran.exit_code;
    if output.json {
        output.answer(&Job::of(one(rental)?, done, work)?)?;
        return Ok(code);
    }
    for text in about(&engine.home, &done.ran) {
        output.note(&text);
    }
    for one in &done.pulled {
        let to = clean(&one.to.to_string_lossy());
        output.note(&format!(
            "{} came back into {to}",
            size(one.files, one.bytes)
        ));
    }
    if let Some(cost) = done.cost {
        output.note(&format!(
            "{name} is gone. It cost about {}",
            self::cost(cost)
        ));
    }
    for path in &done.not_there {
        output.note(&format!(
            "{} was not there, so it did not come back",
            clean(path)
        ));
    }
    if let Some(end) = done.runs_until() {
        output.note(&format!(
            "{}. End it sooner: anyrig down {id}",
            engine.runs_until(&name, end)
        ));
    }
    Ok(code)
}

fn said(stage: &Stage<'_>, name: &str) -> String {
    match stage {
        Stage::Pushing(_) => format!("copying the files to {name}"),
        Stage::Running => format!("running the command on {name}"),
        Stage::Pulling(from, _) => {
            format!("bringing {} back", clean(&from.to_string_lossy()))
        }
        Stage::News(news) => (*news).to_owned(),
        Stage::Again(why) => format!("trying again: {}", why.message),
        Stage::Ending => format!("ending {name}"),
    }
}

fn one(rental: Rental) -> Result<Rented, Refusal> {
    match rental {
        Rental::One(one) => Ok(*one),
        Rental::Several(_) => Err(Refusal::internal("A job has one server")),
    }
}

/// What stands below the plan of the server.
fn work_text(work: &Work) -> String {
    let words: Vec<_> = work
        .command
        .iter()
        .map(|one| one.to_string_lossy())
        .collect();
    let mut text = format!("\nIt runs: {}\n", clean(&words.join(" ")));
    if let Some(picked) = &work.push {
        let (files, bytes) = picked.size();
        let from = clean(&picked.from().to_string_lossy());
        text += &format!("First {} go there from {from}\n", size(files, bytes));
    }
    for wish in &work.pulls {
        let (from, to) = (wish.from.to_string_lossy(), wish.to.to_string_lossy());
        text += &format!("Then {} comes back into {}\n", clean(&from), clean(&to));
    }
    text += if work.keeps {
        "The server stays up until its own end\n"
    } else {
        "Then the server is ended\n"
    };
    text
}

impl Run {
    fn work(&self) -> Result<Work, Refusal> {
        Ok(Work {
            push: self.push.as_deref().map(Picked::of).transpose()?,
            command: self.command.clone(),
            folder: self.cwd.clone(),
            samples: self.sample,
            pulls: Work::wishes(&self.pulls, self.into.as_deref())?,
            keeps: self.keep,
        })
    }
}

impl Job {
    fn planned(server: Rented) -> Self {
        Self {
            server,
            pushed: None,
            ran: None,
            pulled: Vec::new(),
            not_there: Vec::new(),
            runs_until: None,
            cost: None,
        }
    }

    fn of(server: Rented, done: Finished, work: &Work) -> Result<Self, Refusal> {
        let runs_until = done.runs_until();
        let record = done.server;
        let end = record.server().and_then(|server| server.proved_end);
        if end.is_none() {
            return Err(Refusal::internal("A server that ran has no end"));
        }
        let pushed = work.push.as_ref().zip(done.pushed);
        let pushed = pushed.map(|(picked, pushed)| Sent::of(picked, &record, end).arrived(pushed));
        let pulled = done.pulled.into_iter();
        Ok(Self {
            server,
            pushed,
            ran: Some(Executed::of(done.ran, &record.name, end)?),
            pulled: pulled.map(|one| Fetched::of(one, &record, end)).collect(),
            not_there: done.not_there,
            runs_until,
            cost: done.cost,
        })
    }
}

impl Answer for Job {
    /// A person gets what the command itself printed.
    fn text(&self) -> String {
        String::new()
    }
}
