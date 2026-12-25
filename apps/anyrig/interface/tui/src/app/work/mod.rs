//! Starting, extending and ending servers from this screen: what it asks of the engine, what it hears, and
//! what the person has typed so far. The work itself runs elsewhere, so the screen never waits for it.

mod answering;
pub(crate) mod boxes;
mod doing;
mod filling;
pub(crate) mod form;
pub(crate) mod kept;
pub(crate) mod look;

use std::collections::BTreeSet;

use anyrig_actions::{
    accounts::Checked,
    choose::Chosen,
    everything::Holding,
    form::{Field, Form, Wrong},
    jobs::{
        Asking, EndQuote, ExtendQuote, Fact, Job, JobSearch, KeptAct, KeptQuote, KeptSeen,
        PriceSearch, Search, StartQuote,
    },
    kept::registry::Registry,
    own::check::Trouble,
    prices::Prices,
    quota::Limits,
    regions::Regions,
    reserved,
    types::{Listing, Offered},
};
use anyrig_config::Project;
use anyrig_fleets::{fleet, model, pool};
use anyrig_inventory::samples::RunSamples;
use anyrig_jobs::JobsShown;
use anyrig_money::{Bills, Credits, Report, StillBilling};
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd};
use anyrig_usage::view::{RunReport, ServersUse};
use jiff::Timestamp;

use self::{form::Filling, look::Looks};

/// What the ID of a job's row begins with.
pub(crate) const JOB: &str = "job:";

/// What the engine is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    QuoteStart(Form),
    Offers(Search),
    QuoteLonger {
        id: RecordId,
        time: String,
    },
    QuoteEnd(Vec<RecordId>),
    Start {
        key: String,
        form: Form,
        most: Usd,
        project: Option<Project>,
    },
    Longer {
        key: String,
        id: RecordId,
        end: Timestamp,
        most: Usd,
    },
    End {
        key: String,
        ids: Vec<RecordId>,
        typed: String,
    },
    QuoteKept(KeptAct),
    Kept {
        key: String,
        act: KeptAct,
        seen: KeptSeen,
        typed: String,
    },
    Stop(String),
    Forget(String),
    /// Everything below changes nothing. `again` means that the kept lists are not good enough.
    Types {
        again: bool,
    },
    Quotas,
    Reserved,
    Regions {
        again: bool,
    },
    Prices(PriceSearch),
    Choose(JobSearch),
    Accounts,
    OwnServers,
    Everything,
    Samples(RecordId),
    /// The bills. Only a yes of the person sends one that costs money.
    Bills(Asking, Usd),
    Credits(Asking),
    StillBilling,
    Reports,
    /// How busy the servers are, as it is kept, or after a look at them now.
    Usage {
        now: bool,
    },
    /// What the newest runs used.
    Runs,
    Registries,
    /// It looks at the servers of the background jobs. What was agreed to when one was started may follow.
    Background,
    /// What this computer keeps going, from its own records. No provider hears of it.
    Fleets,
    Pools,
    Models,
}

/// What it says to that.
#[derive(Debug)]
pub(crate) enum Answer {
    Quote(Result<Box<Quote>, Wrong>),
    Offers(Result<Vec<Offered>, Wrong>),
    EndQuote(Result<EndQuote, Refusal>),
    /// The work has begun, or why it did not.
    Begun(Result<Box<Job>, Wrong>),
    Told(Result<(), Refusal>),
    Types(Result<Listing, Refusal>),
    Quotas(Result<Limits, Refusal>),
    Reserved(Result<reserved::Listing, Refusal>),
    Regions(Result<Regions, Refusal>),
    Prices(Result<Prices, Refusal>),
    Chosen(Result<Box<Chosen>, Refusal>),
    Accounts(Result<Vec<Checked>, Refusal>),
    OwnServers(Result<Vec<Trouble>, Refusal>),
    Everything(Result<Vec<Holding>, Refusal>),
    Samples(Result<Box<RunSamples>, Refusal>),
    Bills(Result<Bills, Refusal>),
    Credits(Result<Credits, Refusal>),
    StillBilling(Result<StillBilling, Refusal>),
    Reports(Result<Vec<Report>, Refusal>),
    Usage(Result<ServersUse, Refusal>),
    Runs(Result<Vec<RunReport>, Refusal>),
    KeptQuote(Result<KeptQuote, Refusal>),
    Registries(Result<Vec<Registry>, Refusal>),
    Background(Result<JobsShown, Refusal>),
    Fleets(Result<fleet::Listed, Refusal>),
    Pools(Result<pool::Listed, Refusal>),
    Models(Result<model::Listed, Refusal>),
}

/// What a start or an extension would do and cost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Quote {
    /// The numbers alone.
    pub(crate) facts: Vec<Fact>,
    /// Everything that a person has to agree to.
    pub(crate) all: Vec<Fact>,
    pub(crate) most: Usd,
    /// The project file that is in force for a start. The start sends it back, so that it is the same one.
    pub(crate) project: Option<Project>,
    /// The form with the place that anyrig chose, when the form left it open. The start sends this one.
    pub(crate) form: Option<Form>,
    /// The new end of an extension.
    pub(crate) end: Option<Timestamp>,
    /// The question before a start.
    pub(crate) asks: String,
    /// Why it runs there, when anyrig chose the place.
    pub(crate) why: Option<String>,
    /// What to know besides.
    pub(crate) note: Option<String>,
}

impl From<StartQuote> for Quote {
    fn from(quote: StartQuote) -> Self {
        Self {
            facts: quote.facts,
            all: quote.all,
            most: quote.most,
            project: quote.project,
            form: quote.form,
            end: None,
            asks: quote.asks,
            why: quote.chosen.map(|chosen| chosen.reason),
            note: quote.note,
        }
    }
}

impl From<ExtendQuote> for Quote {
    fn from(quote: ExtendQuote) -> Self {
        Self {
            all: quote.facts.clone(),
            facts: quote.facts,
            most: quote.most,
            project: None,
            form: None,
            end: Some(quote.end),
            asks: String::new(),
            why: None,
            note: None,
        }
    }
}

/// Everything that the person has at hand for this.
#[derive(Debug)]
pub(crate) struct Desk {
    /// Newest first.
    pub(crate) jobs: Vec<Job>,
    pub(crate) form: Filling,
    /// What the providers said on the pages that only look.
    pub(crate) looks: Looks,
    /// The servers that were picked one by one, to end them together.
    pub(crate) picked: BTreeSet<String>,
    /// The finished jobs whose result was opened.
    seen: BTreeSet<String>,
    /// What the keys of this screen's requests begin with. Nobody else has it.
    seed: String,
    count: u64,
}

impl Desk {
    pub(super) fn new(seed: String, now: Timestamp) -> Self {
        Self {
            jobs: Vec::new(),
            form: Filling::new(now),
            looks: Looks::default(),
            picked: BTreeSet::new(),
            seen: BTreeSet::new(),
            seed,
            count: 0,
        }
    }

    /// A number for a question. The answer comes back with it.
    fn number(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    /// A key for one request. A repeat has the same one, so it does nothing twice.
    fn key(&mut self) -> String {
        let number = self.number();
        format!("{}-{number}", self.seed)
    }

    pub(crate) fn job(&self, row: &str) -> Option<&Job> {
        let key = row.strip_prefix(JOB)?;
        self.jobs.iter().find(|job| job.key == key)
    }

    pub(crate) fn is_at_work(&self) -> bool {
        self.jobs.iter().any(|job| job.state.is_at_work())
    }

    /// The newest job that the person should know about, from any page.
    pub(crate) fn news(&self) -> Option<&Job> {
        let is_news = |job: &&Job| job.state.is_at_work() || !self.seen.contains(&job.key);
        self.jobs.iter().find(is_news)
    }

    pub(super) fn is_seen(&mut self, row: &str) {
        let key = self
            .job(row)
            .filter(|job| !job.state.is_at_work())
            .map(|job| job.key.clone());
        self.seen.extend(key);
    }
}

/// The ID of a field's row on the form.
pub(crate) fn row_of(field: Field) -> String {
    format!("form.{}", field.title())
}

/// The last row of the form.
pub(crate) const BUTTON: &str = "form.start";
