//! What a page asks when it opens: the providers what they have, and this computer what a server did while a
//! command ran. It changes nothing there, and each answer stays until the person asks again.

use anyrig_actions::{
    accounts::Checked,
    choose::Chosen,
    everything::Holding,
    jobs::{Asking, JobSearch, PriceSearch},
    kept::registry::Registry,
    own::check::Trouble,
    prices::Prices,
    quota::Limits,
    regions::Regions,
    reserved,
    types::Listing,
};
use anyrig_fleets::{fleet, model, pool};
use anyrig_inventory::{samples::RunSamples, view::RunView};
use anyrig_jobs::JobsShown;
use anyrig_money::{Bills, Credits, Report, StillBilling};
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd};
use anyrig_usage::view::{RunReport, ServersUse};
use jiff::{SignedDuration, Timestamp};

use super::{Answer, Ask};
use crate::app::{App, edit::Dialog, msg::Effect};

/// The page whose question can cost money.
const BILL: (&str, &str) = ("spending", "bill");

/// The samples of a run that goes on are asked for again after this long.
const OLD: SignedDuration = SignedDuration::from_secs(5);
/// What is kept on this computer is read again after this time while its page is open. That asks nobody.
const KEPT: SignedDuration = SignedDuration::from_secs(15);

/// One such question, and what was said to it last.
#[derive(Debug)]
pub(crate) struct Look<T> {
    waits_for: Option<u64>,
    /// What was typed for it, on a page that asks for something.
    pub(crate) typed: String,
    /// The last answer that brought something. It stays while a new one is on its way.
    pub(crate) said: Option<(T, Timestamp)>,
    pub(crate) refusal: Option<Refusal>,
}

#[derive(Debug, Default)]
pub(crate) struct Looks {
    pub(crate) types: Look<Listing>,
    pub(crate) regions: Look<Regions>,
    pub(crate) prices: Look<Prices>,
    pub(crate) choose: Look<Chosen>,
    pub(crate) quotas: Look<Limits>,
    pub(crate) reserved: Look<reserved::Listing>,
    pub(crate) accounts: Look<Vec<Checked>>,
    /// What went wrong. What the servers said about themselves is in the snapshot.
    pub(crate) own_servers: Look<Vec<Trouble>>,
    pub(crate) everything: Look<Vec<Holding>>,
    pub(crate) registries: Look<Vec<Registry>>,
    pub(crate) bills: Look<Bills>,
    pub(crate) credits: Look<Credits>,
    pub(crate) still: Look<StillBilling>,
    /// The same month, grouped in several ways.
    pub(crate) report: Look<Vec<Report>>,
    /// Of the run that was opened last.
    samples: Look<Box<RunSamples>>,
    samples_of: Option<RecordId>,
    /// When they were asked for, and whether the run had ended by then.
    samples_asked: Option<(Timestamp, bool)>,
    pub(crate) usage: Look<ServersUse>,
    pub(crate) runs: Look<Vec<RunReport>>,
    pub(crate) background: Look<JobsShown>,
    pub(crate) fleets: Look<fleet::Listed>,
    pub(crate) pools: Look<pool::Listed>,
    pub(crate) models: Look<model::Listed>,
}

impl Looks {
    /// What is known of the samples of this run. Nothing when they were not asked for.
    pub(crate) fn samples(&self, run: &RecordId) -> Option<&Look<Box<RunSamples>>> {
        (self.samples_of.as_ref() == Some(run)).then_some(&self.samples)
    }

    /// Whether to ask for the samples of this run now.
    fn begins_samples(&mut self, run: &RunView, again: bool, number: u64, now: Timestamp) -> bool {
        if self.samples_of.as_ref() != Some(&run.id) {
            self.samples = Look::default();
            self.samples_of = Some(run.id.clone());
        }
        // One that lost its connection brings none any more, and it may stay open for ever.
        let has_ended = !run.is_followed();
        // Once more when it ended, for what came last. A refusal does not hurry the next question.
        let is_old = self.samples_asked.is_some_and(|(at, had_ended)| {
            !had_ended && (has_ended || now.duration_since(at) >= OLD)
        });
        let begins = self.samples.begins(again || is_old, number);
        if begins {
            self.samples_asked = Some((now, has_ended));
        }
        begins
    }
}

impl<T> Default for Look<T> {
    fn default() -> Self {
        Self {
            waits_for: None,
            typed: String::new(),
            said: None,
            refusal: None,
        }
    }
}

impl<T> Look<T> {
    pub(crate) const fn waits(&self) -> bool {
        self.waits_for.is_some()
    }

    const fn is_new(&self) -> bool {
        self.waits_for.is_none() && self.said.is_none() && self.refusal.is_none()
    }

    /// Whether to ask now. A question that is on its way is never asked twice.
    fn begins(&mut self, again: bool, number: u64) -> bool {
        let begins = self.is_new() || again && self.waits_for.is_none();
        if begins {
            self.waits_for = Some(number);
        }
        begins
    }

    /// Whether what is kept here was read too long ago.
    fn is_old(&self, now: Timestamp) -> bool {
        let last = self.said.as_ref().filter(|_| self.refusal.is_none());
        last.is_some_and(|(_, at)| now.duration_since(*at) >= KEPT)
    }

    /// The same for a page that needs words first. Other words are another question, so the answer to the ones
    /// before goes away with them.
    fn begins_with(&mut self, typed: &str, again: bool, number: u64) -> bool {
        if typed.is_empty() {
            return false;
        }
        if self.typed != typed {
            *self = Self {
                typed: typed.to_owned(),
                ..Self::default()
            };
        }
        self.begins(again, number)
    }

    fn heard(&mut self, number: u64, answer: Result<T, Refusal>, now: Timestamp) {
        if self.waits_for != Some(number) {
            return;
        }
        self.waits_for = None;
        match answer {
            Ok(said) => {
                self.said = Some((said, now));
                self.refusal = None;
            }
            Err(why) => self.refusal = Some(why),
        }
    }
}

impl App {
    /// The run that is open and has samples.
    fn opened_run(&self) -> Option<&RunView> {
        let id = self.level()?.item.as_deref()?;
        let mut runs = self.snapshot.as_ref()?.runs.iter();
        runs.find(|run| run.id.as_str() == id && run.is_sampled)
    }

    /// Asks what the page that is open now shows, when nobody has asked yet, or when the person asks again.
    pub(in crate::app) fn look(&mut self, again: bool) -> Vec<Effect> {
        if self.snapshot.is_none() || self.shown.layout.is_small {
            return Vec::new();
        }
        let page = (self.section().id, self.page().id);
        if again && page == BILL && self.asks_to_pay() {
            return Vec::new();
        }
        let run = self.opened_run().cloned();
        // While somebody types, the words are not whole yet.
        let typed = match self.level() {
            Some(level) if level.item.is_none() && !self.searching => level.find.trim().to_owned(),
            _ => String::new(),
        };
        let number = self.desk.number();
        let now = self.now;
        let looks = &mut self.desk.looks;
        let (begins, ask) = match page {
            _ if let Some(run) = run => {
                let begins = looks.begins_samples(&run, again, number, self.now);
                (begins, Ask::Samples(run.id))
            }
            ("catalog", "types") => (looks.types.begins(again, number), Ask::Types { again }),
            ("catalog", "quotas") => (looks.quotas.begins(again, number), Ask::Quotas),
            ("catalog", "reserved") => (looks.reserved.begins(again, number), Ask::Reserved),
            ("catalog", "regions") => (looks.regions.begins(again, number), Ask::Regions { again }),
            ("catalog", "prices") => {
                let begins = looks.prices.begins_with(&typed, again, number);
                let search = PriceSearch {
                    refresh: again,
                    ..crate::pages::prices::search(&typed)
                };
                (begins, Ask::Prices(search))
            }
            ("catalog", "choose") => {
                let begins = looks.choose.begins_with(&typed, again, number);
                let search = JobSearch {
                    refresh: again,
                    ..crate::pages::choose::search(&typed)
                };
                (begins, Ask::Choose(search))
            }
            ("accounts", "cloud") => (looks.accounts.begins(again, number), Ask::Accounts),
            ("accounts", "own-servers") => {
                (looks.own_servers.begins(again, number), Ask::OwnServers)
            }
            ("servers", "all") => (looks.everything.begins(again, number), Ask::Everything),
            // A page that opens never asks for what can cost money, and without a kept answer nobody knows yet
            // what a question costs.
            BILL if again && looks.bills.said.is_some() => (
                looks.bills.begins(again, number),
                Ask::Bills(Asking::Again, Usd::ZERO),
            ),
            BILL => (
                looks.bills.begins(again, number),
                Ask::Bills(Asking::Kept, Usd::ZERO),
            ),
            ("spending", "credits") => {
                let ask = if again { Asking::Again } else { Asking::IfOld };
                (looks.credits.begins(again, number), Ask::Credits(ask))
            }
            ("spending", "still-billing") => (looks.still.begins(again, number), Ask::StillBilling),
            ("spending", "reports") => (looks.report.begins(again, number), Ask::Reports),
            // Only the person's own r opens a connection to the servers.
            ("servers", "use" | "running") => {
                let begins = again || looks.usage.is_old(now);
                let ask = Ask::Usage {
                    now: again && page.1 == "use",
                };
                (looks.usage.begins(begins, number), ask)
            }
            ("runs", "commands") => {
                let begins = again || looks.runs.is_old(now);
                (looks.runs.begins(begins, number), Ask::Runs)
            }
            ("storage", "registries") => (looks.registries.begins(again, number), Ask::Registries),
            ("runs", "jobs") => (looks.background.begins(again, number), Ask::Background),
            ("servers", "fleets") => (looks.fleets.begins(again, number), Ask::Fleets),
            ("servers", "pools") => (looks.pools.begins(again, number), Ask::Pools),
            ("servers", "models") => (looks.models.begins(again, number), Ask::Models),
            _ => return Vec::new(),
        };
        let effect = begins.then(|| Effect::Ask {
            number,
            ask: Box::new(ask),
        });
        effect.into_iter().collect()
    }

    /// Reads the open page again with every new snapshot, when it comes from this computer's own records. Those
    /// change while a fleet works, and no provider is asked for them.
    pub(in crate::app) fn look_at_own(&mut self) -> Vec<Effect> {
        let is_own = ["fleets", "pools", "models"].contains(&self.page().id);
        if is_own { self.look(true) } else { Vec::new() }
    }

    /// Opens the question whether to pay for the bill, when asking for it costs something.
    fn asks_to_pay(&mut self) -> bool {
        let looks = &self.desk.looks;
        let Some((bills, _)) = &looks.bills.said else {
            return false;
        };
        if bills.next_question == Usd::ZERO || looks.bills.waits() {
            return false;
        }
        let price = bills.next_question;
        self.said = None;
        self.dialog = Some(Dialog::Pay(price));
        true
    }

    /// The person agreed to the price.
    pub(super) fn pays(&mut self, agreed: Usd) -> Vec<Effect> {
        let number = self.desk.number();
        if !self.desk.looks.bills.begins(true, number) {
            return Vec::new();
        }
        vec![Effect::Ask {
            number,
            ask: Box::new(Ask::Bills(Asking::Again, agreed)),
        }]
    }

    /// Takes an answer to one of these questions, and gives back any other one.
    pub(super) fn seen(&mut self, number: u64, answer: Answer) -> Option<Answer> {
        let (looks, now) = (&mut self.desk.looks, self.now);
        match answer {
            Answer::Types(said) => looks.types.heard(number, said, now),
            Answer::Quotas(said) => looks.quotas.heard(number, said, now),
            Answer::Reserved(said) => looks.reserved.heard(number, said, now),
            Answer::Regions(said) => looks.regions.heard(number, said, now),
            Answer::Prices(said) => looks.prices.heard(number, said, now),
            Answer::Chosen(said) => {
                looks.choose.heard(number, said.map(|chosen| *chosen), now);
            }
            Answer::Accounts(said) => looks.accounts.heard(number, said, now),
            Answer::OwnServers(said) => looks.own_servers.heard(number, said, now),
            Answer::Everything(said) => looks.everything.heard(number, said, now),
            Answer::Samples(said) => looks.samples.heard(number, said, now),
            Answer::Bills(said) => looks.bills.heard(number, said, now),
            Answer::Credits(said) => looks.credits.heard(number, said, now),
            Answer::StillBilling(said) => looks.still.heard(number, said, now),
            Answer::Reports(said) => looks.report.heard(number, said, now),
            Answer::Usage(said) => looks.usage.heard(number, said, now),
            Answer::Runs(said) => looks.runs.heard(number, said, now),
            Answer::Registries(said) => looks.registries.heard(number, said, now),
            Answer::Background(said) => looks.background.heard(number, said, now),
            Answer::Fleets(said) => looks.fleets.heard(number, said, now),
            Answer::Pools(said) => looks.pools.heard(number, said, now),
            Answer::Models(said) => looks.models.heard(number, said, now),
            other => return Some(other),
        }
        None
    }
}
