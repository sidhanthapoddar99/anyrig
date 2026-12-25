//! anyrig's own count beside the provider's bill, with a name for every difference.
//!
//! The two are never added and never averaged. What nothing explains is shown with its amount, also when it is
//! large, because that is where a server that nobody knows would show.

mod explain;
mod names;
mod sides;

use anyrig_caps::{Book, sum};
use anyrig_provider_contract::Part;
use anyrig_store::money::{KeptBill, KeptLine, Of};
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, server};
use jiff::{Timestamp, tz::TimeZone};
use schemars::JsonSchema;
use serde::Serialize;

pub use names::{Name, State};

use crate::{Desk, Month, Net, fresh, keep};

/// What [`Comparison::not_told`] is, in the words of every face.
pub const NOT_TOLD: &str = "Storage and traffic without a tag of anyrig. The bill does not say whose it is. It is in \
                            no other number.";

/// What one question about the bills gives: one row for each account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Bills {
    pub month: Month,
    /// Such as `December 2026`.
    pub title: String,
    pub accounts: Vec<Comparison>,
    /// What asking about bills has cost in this calendar month of the computer.
    pub asked_for: Usd,
    /// What asking all of them again would cost now. A person is told before.
    pub next_question: Usd,
    /// The same for only those whose bill is not kept or is too old.
    pub due_question: Usd,
}

/// One named difference between the count and the bill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Gap {
    pub name: Name,
    pub title: String,
    /// What it adds to the count to come to the bill.
    pub amount: Net,
    /// Where it comes from, in a sentence.
    pub says: String,
}

/// One server or one kept thing in both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ThingBill {
    pub id: RecordId,
    /// Such as `server` or `snapshot`.
    pub kind: String,
    pub name: String,
    /// anyrig's own count in this month. Nothing when it cannot be told.
    pub counted: Option<Usd>,
    /// What the bill has for it. Nothing when no line is about it, which is not the same as 0.
    pub billed: Option<Usd>,
}

/// One account's month, by anyrig and by its provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Comparison {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    /// The provider's own ID of the account that was asked about.
    pub account_id: Option<String>,
    /// The time zone in which the provider cuts its months. The count here is cut there too.
    pub zone: String,
    pub state: State,
    /// The state in a word, and in a sentence.
    pub word: String,
    pub says: String,
    /// What a person can do about it, where there is something.
    pub fix: Option<String>,
    /// anyrig's own count for this month.
    pub counted: Usd,
    /// True when the cost of something cannot be told, or when a record cannot be read. The count is then the least it
    /// can be.
    pub at_least: bool,
    /// What the provider bills for what anyrig started, with the tax, the credits and the refunds of the whole
    /// account. Nothing without a bill that can be compared.
    pub billed: Option<Net>,
    /// The bill without the count.
    pub difference: Option<Net>,
    /// The largest first. Together they are the whole difference.
    pub gaps: Vec<Gap>,
    /// What the bill has for things that this computer's anyrig did not start. It is in no other number here.
    pub not_ours: Option<Usd>,
    /// What it has for storage and traffic without a tag and without an ID. Nobody can tell whose it is, so it is not
    /// explained, and it is in no other number here either.
    pub not_told: Option<Usd>,
    /// The bill of the whole account.
    pub whole: Option<Net>,
    /// The servers first, and then what is kept.
    pub things: Vec<ThingBill>,
    /// Until when the provider had counted.
    #[schemars(with = "Option<String>")]
    pub counted_until: Option<Timestamp>,
    /// When the provider said all this.
    #[schemars(with = "Option<String>")]
    pub read_at: Option<Timestamp>,
    /// What the next question about it costs. Nothing when its provider tells no bill.
    pub question_cost: Option<Usd>,
    /// Whether the answer is new enough that asking again would tell nothing more.
    pub is_fresh: bool,
    /// Why the last question failed. An older bill still stands here then, with its date.
    pub problem: Option<Refusal>,
}

/// Which account a comparison is about.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Whom<'a> {
    pub(crate) name: &'a str,
    pub(crate) provider: &'a str,
    pub(crate) profile: &'a str,
    /// As the last answer had it.
    pub(crate) account_id: Option<&'a str>,
    /// As the provider names it.
    pub(crate) zone: &'a str,
}

impl Whom<'_> {
    /// Before anybody has asked, every server of the login is meant.
    fn has(&self, its: &server::Account) -> bool {
        (its.provider.as_str(), its.profile.as_str()) == (self.provider, self.profile)
            && self.account_id.is_none_or(|id| id == its.account_id)
    }
}

/// One account of the config, and what is known of it before its kept bill is read.
#[derive(Clone, Debug)]
pub struct Account<'a> {
    pub name: &'a str,
    pub provider: &'a str,
    pub profile: &'a str,
    /// The zone in which its provider cuts a month, and what a question costs. Or why there is no bill.
    pub billing: Result<(&'a str, Usd), Refusal>,
    /// Why the question that was just asked failed.
    pub problem: Option<Refusal>,
}

impl Comparison {
    /// What is kept about this account's month beside anyrig's own count. It asks nobody.
    pub fn of(
        desk: Desk<'_>,
        book: &Book<'_>,
        month: Month,
        account: Account<'_>,
    ) -> Result<Self, Refusal> {
        let Account {
            name,
            provider,
            profile,
            billing,
            problem,
        } = account;
        let account_id = desk.store.last_account(provider, profile, desk.now)?;
        let bill = match &account_id {
            Some(account_id) => {
                let of = Of {
                    provider,
                    profile,
                    account_id,
                };
                desk.store.newest_bill(of, &month.to_string())?
            }
            None => None,
        };
        // A bill that is kept says itself where its month was cut.
        let zone = bill.as_ref().map(|bill| bill.zone.as_str());
        let zone = zone.or_else(|| billing.as_ref().ok().map(|(zone, _)| *zone));
        let whom = Whom {
            name,
            provider,
            profile,
            account_id: account_id.as_deref(),
            zone: zone.unwrap_or("UTC"),
        };
        let mut out = compare(desk, whom, month, book, bill.as_ref())?;
        out.question_cost = billing.as_ref().ok().map(|(_, cost)| *cost);
        out.problem = problem.or_else(|| billing.err());
        if let Some(why) = out.problem.clone().filter(|_| bill.is_none()) {
            out.state = State::Cannot;
            State::Cannot.word().clone_into(&mut out.word);
            out.says = why.message;
            out.fix = Some(why.fix);
        }
        Ok(out)
    }
}

impl Bills {
    /// The rows of all accounts together.
    pub fn of(desk: Desk<'_>, month: Month, accounts: Vec<Comparison>) -> Result<Self, Refusal> {
        let (from, to) = Month::at(desk.now, desk.zone).edges(desk.zone)?;
        let cost = |one: &Comparison| one.question_cost.unwrap_or_default();
        Ok(Self {
            title: month.title(),
            month,
            asked_for: desk.store.cost_of_asking(from, to)?,
            next_question: sum(accounts.iter().map(cost))?,
            due_question: sum(accounts.iter().filter(|one| !one.is_fresh).map(cost))?,
            accounts,
        })
    }
}

/// Puts both side by side. `book` holds every server and every kept thing, open or gone.
pub(crate) fn compare(
    desk: Desk<'_>,
    whom: Whom<'_>,
    month: Month,
    book: &Book<'_>,
    bill: Option<&KeptBill>,
) -> Result<Comparison, Refusal> {
    let zone = TimeZone::get(whom.zone).map_err(|_| {
        Refusal::internal(format!(
            "{} cuts its months in the time zone {}, which nobody knows here",
            whom.provider, whom.zone
        ))
    })?;
    let edges = month.edges(&zone)?;
    let mut servers = Vec::new();
    // Each line is about one server at most, or it would count twice.
    let mut free: Vec<&KeptLine> = bill.into_iter().flat_map(|bill| &bill.lines).collect();
    for money in book
        .servers
        .iter()
        .filter(|one| whom.has(&one.record.account))
    {
        let ran = money.cost.is_none_or(|cost| {
            cost.seconds_between(edges.0, edges.1) > 0 || cost.between(edges.0, edges.1) > Usd::ZERO
        });
        let lines = its_lines(&mut free, |line, part| match (&line.tag, &line.thing) {
            // A snapshot that somebody made of its disk can carry its tag too. That one is another thing.
            (Some(tag), _) => *tag == money.record.id && !sides::is_kept(part),
            (None, Some(thing)) => {
                money.server.provider_id.as_ref() == Some(thing)
                    || money.server.parts.contains(thing)
            }
            (None, None) => false,
        })?;
        if ran || !lines.is_empty() {
            servers.push(explain::Its { money, lines });
        }
    }
    let mut kept = Vec::new();
    for money in book.kept.iter().filter(|one| whom.has(&one.record.account)) {
        let lines = its_lines(&mut free, |line, _| match (&line.tag, &line.thing) {
            (Some(tag), _) => tag == money.id(),
            (None, Some(thing)) => {
                money.kept.provider_id.as_ref() == Some(thing) || money.kept.parts.contains(thing)
            }
            (None, None) => false,
        })?;
        if money.was_there(edges.0, edges.1) || !lines.is_empty() {
            kept.push(explain::ItsKept { money, lines });
        }
    }
    let known = servers.iter().filter_map(|its| its.money.cost);
    let known = known.map(|cost| cost.between(edges.0, edges.1));
    let of_kept = kept
        .iter()
        .map(|its| its.money.between(edges.0, edges.1))
        .collect::<Result<Vec<_>, _>>()?;
    let counted = sum(known.chain(of_kept))?;
    let cannot_tell = |its: &explain::Its<'_, '_>| {
        its.money.cost.is_none() && its.money.server.gone_at.is_none_or(|gone| gone >= edges.0)
    };
    // What a person said about a damaged record is in no line of the count, because nothing tells its server apart.
    let is_ours = |its: &anyrig_caps::Stated<'_>| its.account.is_none() || whom.has(its.at);
    let mut stated = book.stated().filter(is_ours);
    let at_least = book.may_miss_a_server(edges.0)
        || book.may_miss_kept(edges.0)
        || servers.iter().any(cannot_tell)
        || stated.any(|its| its.cost.between(edges.0, edges.1) > Usd::ZERO);
    let mut out = Comparison {
        account: whom.name.to_owned(),
        provider: whom.provider.to_owned(),
        account_id: whom.account_id.map(ToOwned::to_owned),
        zone: whom.zone.to_owned(),
        state: State::NotAsked,
        word: String::new(),
        says: "Nobody has asked the provider about this month yet".to_owned(),
        fix: None,
        counted,
        at_least,
        billed: None,
        difference: None,
        gaps: Vec::new(),
        not_ours: None,
        not_told: None,
        whole: None,
        things: servers
            .iter()
            .map(|its| its.row(edges))
            .chain(kept.iter().map(|its| its.row(edges)))
            .collect::<Result<_, _>>()?,
        counted_until: bill.and_then(|bill| bill.counted_until),
        read_at: bill.map(|bill| bill.read_at),
        question_cost: None,
        is_fresh: bill.is_some_and(|bill| fresh::bill(bill.read_at, bill.is_final, desk.now)),
        problem: None,
    };
    if let Some(bill) = bill {
        let (unread, free): (Vec<_>, Vec<_>) = free
            .into_iter()
            .partition(|line| sides::is_unread(desk, book, line));
        let ours = sides::Ours {
            book,
            servers: &servers,
            kept: &kept,
            unread: &unread,
            free: &free,
        };
        sides::side_by_side(&mut out, bill, &ours, (&zone, edges))?;
    }
    out.word = out.state.word().to_owned();
    Ok(out)
}

/// The lines about one thing: those with its tag, and those that name it or a part of it by the provider's own ID. A
/// tag goes before an ID. They are taken out of `free`.
fn its_lines<'a>(
    free: &mut Vec<&'a KeptLine>,
    is_its: impl Fn(&KeptLine, Part) -> bool,
) -> Result<Vec<explain::Read<'a>>, Refusal> {
    let mut its = Vec::new();
    let mut others = Vec::new();
    for line in free.iter().copied() {
        let (kind, part) = keep::read(line)?;
        if is_its(line, part) {
            its.push((kind, part, line));
        } else {
            others.push(line);
        }
    }
    *free = others;
    Ok(its)
}
