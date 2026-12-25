//! Where the numbers come from, and where a change and the work for a server go.

use std::{
    sync::{
        Arc,
        mpsc::{Receiver, Sender},
    },
    thread,
    time::Duration,
};

use anyrig_actions::jobs::{Job, Jobs, Search};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_inventory::{Inventory, view::Snapshot};
use anyrig_jobs::{JobShown, Tending, Ways};
use anyrig_types::cause::Refusal;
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
    pub(crate) ways: Ways,
}

impl Source for Own {
    fn read(&self) -> Result<Snapshot, Refusal> {
        self.inventory.read()
    }

    fn change(&self, key: &str, new: &Value) -> Result<(), Refusal> {
        self.inventory.change(key, new)
    }

    fn ask(&self, ask: Ask) -> Answer {
        match ask {
            Ask::Background => Answer::Background(background(self.ways, self.inventory.home())),
            ask => ask_of(&self.jobs, ask),
        }
    }

    fn jobs(&self) -> Vec<Job> {
        self.jobs.list()
    }
}

/// Looks at every open background job, and gives all of them, the newest first.
pub(crate) fn background(ways: Ways, home: &Home) -> Result<Vec<JobShown>, Refusal> {
    let jobs = anyrig_jobs::Jobs::open(ways, home.clone())?;
    anyrig_actions::run(jobs.tend_all(Tending::default(), &Asked::default()))?;
    let view = jobs.view(false)?;
    if let Some(why) = view.damaged.into_iter().next() {
        return Err(why);
    }
    let ids = view.jobs.iter().filter_map(|line| line.id.parse().ok());
    ids.take(MOST_JOBS).map(|id| jobs.show(&id)).collect()
}

pub(crate) fn ask_of(jobs: &Jobs, ask: Ask) -> Answer {
    match ask {
        Ask::QuoteStart(form) => Answer::Quote(jobs.quote_start(&form).map(Quote::from)),
        Ask::Offers(search) => Answer::Offers(jobs.offers(&search)),
        Ask::QuoteLonger { id, time } => {
            Answer::Quote(jobs.quote_extension(&id, &time).map(Quote::from))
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
        Ask::Types => Answer::Types(jobs.types(&Search::default())),
        Ask::Accounts => Answer::Accounts(jobs.accounts()),
        Ask::Everything => Answer::Everything(jobs.everything()),
        Ask::Background => Answer::Background(Err(Refusal::internal(
            "The background jobs are asked for elsewhere",
        ))),
    }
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
