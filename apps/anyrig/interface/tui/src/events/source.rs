//! Where the numbers come from, and where a change and the work for a server go.

use std::{
    sync::{
        Arc,
        mpsc::{Receiver, Sender},
    },
    thread,
    time::Duration,
};

use anyrig_actions::{
    Engine, Providers,
    jobs::{BillSearch, CreditSearch, Job, Jobs, RegionSearch, ReportSearch, Search},
};
use anyrig_fleets::{fleet, model, pool};
use anyrig_inventory::{Inventory, samples::DRAWN, view::Snapshot};
use anyrig_jobs::JobsShown;
use anyrig_money::Report;
use anyrig_types::cause::Refusal;
use anyrig_usage as usage;
use serde_json::Value;

use super::threads::{Mail, start};
use crate::app::{
    msg::Msg,
    work::{Answer, Ask, Quote},
};

/// Nothing is asked for while the person still types. It would only make a provider answer less.
const PAUSE: Duration = Duration::from_millis(250);
/// How many jobs a screen takes. The rest is for anyrig jobs --all.
const MOST_JOBS: usize = 200;

pub(crate) trait Source: Send + Sync + 'static {
    fn read(&self) -> Result<Snapshot, Refusal>;
    fn change(&self, key: &str, new: &Value) -> Result<(), Refusal>;
    /// A provider may take long to answer, so this never runs on the screen's thread.
    fn ask(&self, ask: Ask) -> Answer;
    fn jobs(&self) -> Vec<Job>;
}

/// This computer's own.
pub(crate) struct Own {
    pub(crate) inventory: Inventory,
    pub(crate) jobs: Jobs,
}

impl Source for Own {
    fn read(&self) -> Result<Snapshot, Refusal> {
        self.inventory.read()
    }

    fn change(&self, key: &str, new: &Value) -> Result<(), Refusal> {
        self.inventory.change(key, new)
    }

    fn ask(&self, ask: Ask) -> Answer {
        ask_of(&self.inventory, &self.jobs, ask)
    }

    fn jobs(&self) -> Vec<Job> {
        self.jobs.list()
    }
}

fn background(providers: Providers, inventory: &Inventory) -> Result<JobsShown, Refusal> {
    let engine = Engine::to_look(providers, inventory.home().clone())?;
    anyrig_actions::run(anyrig_jobs::Jobs::of(&engine).look_and_show(MOST_JOBS))
}

pub(crate) fn ask_of(inventory: &Inventory, jobs: &Jobs, ask: Ask) -> Answer {
    match ask {
        Ask::QuoteStart(form) => {
            let quote = jobs.quote_start(&form).map(Quote::from);
            Answer::Quote(quote.map(Box::new))
        }
        Ask::Offers(search) => Answer::Offers(jobs.offers(&search)),
        Ask::QuoteLonger { id, time } => {
            let quote = jobs.quote_extension(&id, &time).map(Quote::from);
            Answer::Quote(quote.map(Box::new))
        }
        Ask::QuoteEnd(ids) => Answer::EndQuote(jobs.quote_end(&ids)),
        Ask::Start {
            key,
            form,
            most,
            project,
        } => Answer::Begun(jobs.start(&key, &form, most, project).map(Box::new)),
        Ask::Longer { key, id, end, most } => begun(jobs.extend(&key, &id, end, most)),
        Ask::End { key, ids, typed } => begun(jobs.end(&key, &ids, &typed)),
        Ask::Stop(key) => Answer::Told(jobs.stop(&key).map(drop)),
        Ask::Forget(key) => Answer::Told(jobs.forget(&key)),
        Ask::Types { again } => Answer::Types(jobs.types(&Search {
            refresh: again,
            ..Search::default()
        })),
        Ask::Quotas => Answer::Quotas(jobs.quotas()),
        Ask::Reserved => Answer::Reserved(jobs.reserved()),
        Ask::Regions { again } => Answer::Regions(jobs.regions(&RegionSearch {
            refresh: again,
            ..RegionSearch::default()
        })),
        Ask::Prices(search) => Answer::Prices(jobs.prices(&search)),
        Ask::Choose(search) => {
            let chosen = jobs.choose(&search).map(Box::new);
            Answer::Chosen(chosen.map_err(|wrong| wrong.refusal))
        }
        Ask::Accounts => Answer::Accounts(jobs.accounts()),
        Ask::OwnServers => Answer::OwnServers(jobs.own_servers()),
        Ask::Everything => Answer::Everything(jobs.everything()),
        Ask::Samples(run) => {
            Answer::Samples(inventory.samples(Some(&run), Some(DRAWN)).map(Box::new))
        }
        Ask::Bills(ask, agreed) => Answer::Bills(jobs.bills(&BillSearch {
            ask,
            agreed,
            ..BillSearch::default()
        })),
        Ask::Credits(ask) => Answer::Credits(jobs.credits(CreditSearch { ask })),
        Ask::StillBilling => Answer::StillBilling(jobs.still_billing()),
        Ask::Reports => Answer::Reports(reports(jobs)),
        Ask::Usage { now } => {
            let asked = usage::Asked::default();
            Answer::Usage(usage::ask::servers(
                jobs.providers(),
                inventory,
                &asked,
                now,
            ))
        }
        Ask::Runs => Answer::Runs(usage::ask::runs(inventory.home())),
        Ask::Registries => Answer::Registries(jobs.registries()),
        Ask::QuoteKept(act) => Answer::KeptQuote(jobs.quote_kept(&act)),
        Ask::Kept {
            key,
            act,
            seen,
            typed,
        } => begun(jobs.kept(&key, &act, &seen, &typed)),
        Ask::Background => Answer::Background(background(jobs.providers(), inventory)),
        Ask::Fleets => Answer::Fleets(
            jobs.to_look()
                .and_then(|engine| fleet::listed(&engine, false)),
        ),
        Ask::Pools => Answer::Pools(jobs.to_look().and_then(|engine| pool::listed(&engine))),
        Ask::Models => Answer::Models(
            jobs.to_look()
                .and_then(|engine| model::listed(&engine, false)),
        ),
    }
}

/// How the page groups this month.
const GROUPED: [&str; 3] = ["project", "server", "day"];

fn reports(jobs: &Jobs) -> Result<Vec<Report>, Refusal> {
    let by = |by: &str| {
        let search = ReportSearch {
            by: by.to_owned(),
            ..ReportSearch::default()
        };
        jobs.report(&search, usage::hours_seen)
    };
    GROUPED.into_iter().map(by).collect()
}

fn begun(job: Result<Job, Refusal>) -> Answer {
    Answer::Begun(job.map(Box::new).map_err(Into::into))
}

/// Each question on a thread of its own, so a provider that hangs holds nothing else up.
pub(super) fn ask(source: &Arc<impl Source>, number: u64, ask: Ask, mail: &Sender<Mail>) {
    let source = source.clone();
    let asked = start("ask", mail, move |mail| {
        let answer = source.ask(ask);
        let _ = mail.send(Mail::Said(Msg::Heard {
            number,
            answer: Box::new(answer),
        }));
    });
    if let Err(e) = asked {
        let _ = mail.send(Mail::Failed(format!("no more threads: {e}")));
    }
}

/// Prices, once the person has stopped typing. Only the newest question is asked.
pub(super) fn quotes(
    source: &Arc<impl Source>,
    wanted: &Receiver<(u64, Ask)>,
    mail: &Sender<Mail>,
) {
    while let Ok(mut newest) = wanted.recv() {
        while let Ok(newer) = wanted.recv_timeout(PAUSE) {
            newest = newer;
        }
        ask(source, newest.0, newest.1, mail);
    }
}

/// Tells the screen about each change of the work. Several at once are one message.
pub(super) fn follow(source: &impl Source, changed: &Receiver<()>, mail: &Sender<Mail>) {
    while changed.recv().is_ok() {
        while changed.try_recv().is_ok() {}
        if mail.send(Mail::Said(Msg::Jobs(source.jobs()))).is_err() {
            return;
        }
        if mail.send(Mail::ReadAgain).is_err() {
            return;
        }
        // The steps of one server come fast at times, and nobody reads faster than this.
        thread::sleep(Duration::from_millis(20));
    }
}
