//! The work itself. Each piece runs on a thread of its own, so a provider that takes its time holds up no answer.

use std::{thread, time::Duration};

use anyrig_actions::{Engine, Open, Providers, Settled, Settling, run, types};
use anyrig_base::{home::Home, steps};
use anyrig_config::Config;
use anyrig_fleets::keeper;
use anyrig_jobs::{Due, Jobs};
use anyrig_provider_contract::names::without_names;
use anyrig_types::{cause::Refusal, words::count};
use tokio::sync::oneshot;

/// How long the price list of one account may take.
const PRICES: Duration = Duration::from_secs(90);

/// What came of looking at the open servers.
pub(crate) struct Looked {
    pub(crate) settled: Vec<Settled>,
    pub(crate) open: Vec<Open>,
}

/// What came of asking for the prices: how many lists there are, and what is wrong with the others.
pub(crate) struct Priced {
    pub(crate) lists: usize,
    pub(crate) problems: Vec<String>,
    /// The person turned it off.
    pub(crate) is_off: bool,
}

/// Does the work on a thread of its own.
pub(crate) fn beside<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> oneshot::Receiver<T> {
    let (say, said) = oneshot::channel();
    thread::spawn(move || say.send(work()));
    said
}

/// Compares every open server with what its provider says, and finishes what stopped halfway.
pub(crate) fn servers(providers: Providers, home: &Home) -> Result<Looked, Refusal> {
    let engine = Engine::to_look(providers, home.clone())?;
    let settled = run(engine.settle(&[]))?;
    let open = engine.still_open()?;
    steps::reached("service.looked");
    Ok(Looked { settled, open })
}

/// What is open, by the records alone.
pub(crate) struct StillOpen {
    pub(crate) servers: Vec<Open>,
    pub(crate) jobs: Vec<Due>,
    /// Whether a fleet, a pool or a model is.
    pub(crate) has_fleets: bool,
}

pub(crate) fn still_open(providers: Providers, home: &Home) -> Result<StillOpen, Refusal> {
    let engine = Engine::to_look(providers, home.clone())?;
    Ok(StillOpen {
        servers: engine.still_open()?,
        jobs: Jobs::of(&engine).due()?,
        has_fleets: keeper::has_work(&engine)?,
    })
}

/// Asks for the types and prices of every account, so that the next person who wants them has them at once.
pub(crate) fn prices(providers: Providers, home: &Home) -> Result<Priced, Refusal> {
    let mut config = Config::read(&home.config(), providers.names)?;
    config
        .accounts
        .retain(|_, account| account.region.is_some() && (providers.is_built)(&account.provider));
    let is_off = !config.catalog.refresh;
    let Some(listing) = types::keep_new(providers, home, &config, PRICES)? else {
        return Ok(Priced {
            lists: 0,
            problems: Vec::new(),
            is_off,
        });
    };
    let problems = listing.asked.iter().filter_map(|one| {
        let why = one.problem.as_ref().map(|why| without_names(why).message);
        let why = why.or_else(|| one.old.clone())?;
        Some(format!("{}: {}", one.account, why.trim_end_matches('.')))
    });
    let problems: Vec<_> = problems.collect();
    Ok(Priced {
        lists: listing.asked.len() - problems.len(),
        problems,
        is_off,
    })
}

/// Whether nothing is left to do about it.
const fn is_over(outcome: Settling) -> bool {
    matches!(
        outcome,
        Settling::Ended
            | Settling::HadEnded
            | Settling::WentEarly
            | Settling::TakenBack
            | Settling::PastItsDate
    )
}

impl Looked {
    /// What was finished, one line each. One that went before its end is over too, and a person reads here that it did.
    pub(crate) fn finished(&self) -> Vec<String> {
        self.of(is_over)
    }

    /// What could not be settled, one line each.
    pub(crate) fn problems(&self) -> Vec<String> {
        self.of(|outcome| !is_over(outcome))
    }

    fn of(&self, which: fn(Settling) -> bool) -> Vec<String> {
        let its = self.settled.iter().filter(|one| which(one.outcome));
        its.map(|one| sentence(&one.to_keep().text())).collect()
    }

    pub(crate) fn says(&self) -> String {
        match (self.problems().first(), self.open.len()) {
            (Some(problem), _) => problem.clone(),
            // Without a number, because more may have been started since.
            (None, 0) => "No server was open".to_owned(),
            (None, _) => "All stand as recorded".to_owned(),
        }
    }
}

impl Priced {
    pub(crate) fn says(&self) -> String {
        match (self.problems.as_slice(), self.lists) {
            _ if self.is_off => "Turned off by catalog.refresh in config.toml".to_owned(),
            ([], 0) => "No account has a region".to_owned(),
            ([], lists) => format!("{} up to date", count(lists, "list")),
            (problems, _) => sentence(&problems.join(". ")),
        }
    }
}

/// With a capital letter.
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}
