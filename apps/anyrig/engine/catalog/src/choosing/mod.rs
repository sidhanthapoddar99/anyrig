//! Where a job runs best. The person's own servers come first, then credits that expire soonest, then the
//! lowest price.
//!
//! It is given everything and asks nobody, so each case is a test. It reads no clock and names no provider.

mod order;
mod reason;

use std::collections::BTreeMap;

use anyrig_types::{cause::Refusal, money::Usd, server::Capacity, specs::Specs};
use jiff::{SignedDuration, Timestamp};

pub use order::choose;
pub use reason::{none_fits, says};

use crate::need::Need;

/// What has to run.
#[derive(Clone, Debug)]
pub struct Job {
    pub need: Need,
    /// The provider's own word, when the person named one.
    pub server_type: Option<String>,
    /// The account that has to pay, when somebody named one. The person's own servers are out then.
    pub account: Option<Named>,
    pub capacity: Allowed,
    /// The job runs near a region that the person named, so the way there breaks a tie.
    pub is_near: bool,
    pub start: Timestamp,
    pub end: Timestamp,
    /// How much it sends to the internet, when somebody said it.
    pub traffic_out_gib: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub account: String,
    pub by: By,
}

/// Who named the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The person, with this request.
    Request,
    /// `defaults.account` in the config.
    Config,
}

/// How the capacity may be bought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allowed {
    Only(Capacity),
    Any,
}

impl Allowed {
    pub fn takes(self, capacity: Capacity) -> bool {
        match self {
            Self::Only(only) => only == capacity,
            Self::Any => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// One of the person's own servers. Nothing is rented there.
    Own {
        server: String,
        free_cpus: Option<u32>,
    },
    Rented {
        account: String,
        provider: String,
        region: String,
        server_type: String,
        capacity: Capacity,
    },
}

/// Something that could run the job. What nobody knows of it is `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub place: Place,
    pub specs: Specs,
    /// The most that an hour can cost. This is what a cap sets aside.
    pub price_per_hour: Usd,
    /// What an hour costs at this moment, where that is less.
    pub now_per_hour: Option<Usd>,
    /// The least that a start costs, however short it is.
    pub least: Option<Usd>,
    pub traffic_out_per_gib: Option<Usd>,
    /// What an hour still costs after the server's own end, until anyrig deletes it. Nobody knows how long that
    /// takes, so it is said and is in no cost.
    pub after_end_per_hour: Option<Usd>,
    /// What the provider says of a stranger's machine.
    pub host: Option<String>,
    /// When the offer ends, whatever the job does.
    pub until: Option<Timestamp>,
    pub distance_km: Option<u32>,
    pub is_home_region: bool,
    /// Why it is out, as far as that has nothing to do with the job itself.
    pub barred: Option<Out>,
}

/// Why something cannot run the job. Each candidate has the first one that is true, in this order, because no
/// price is low enough to pass a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    ProjectForbids,
    /// This version of anyrig cannot use it.
    NotBuilt,
    /// Its machines belong to strangers, and nobody named it.
    Strangers,
    /// The account has not turned the region on.
    RegionOff,
    /// It is not certain to have what the job needs.
    DoesNotFit,
    /// Its price is old, because the provider did not answer.
    TooOld,
    EndsTooSoon,
    /// Every start there is refused, such as when nobody can tell what is left of a cap.
    Refused,
    /// No cap on spending covers the account, and a start asks for one first.
    NoCap,
    Cap {
        cap: String,
        left: Usd,
    },
    /// The person's own server has something else to do.
    Busy,
    /// The person's own server does not answer.
    NotReachable,
}

impl Out {
    /// The word for a program.
    pub const fn word(&self) -> &'static str {
        match self {
            Self::ProjectForbids => "project-forbids",
            Self::NotBuilt => "not-built",
            Self::Strangers => "strangers",
            Self::RegionOff => "region-off",
            Self::DoesNotFit => "does-not-fit",
            Self::TooOld => "too-old",
            Self::EndsTooSoon => "ends-too-soon",
            Self::Refused => "refused",
            Self::NoCap => "no-cap",
            Self::Cap { .. } => "cap",
            Self::Busy => "busy",
            Self::NotReachable => "not-reachable",
        }
    }

    /// How little it would take to let it run after all. A person hears of the closest one when nothing fits, and
    /// more room under a cap is easier to give than another machine.
    pub(crate) const fn closeness(&self) -> u8 {
        match self {
            Self::ProjectForbids => 0,
            Self::NotBuilt => 1,
            Self::RegionOff => 2,
            Self::Strangers => 3,
            Self::DoesNotFit => 4,
            Self::TooOld => 5,
            Self::EndsTooSoon => 6,
            Self::NotReachable => 7,
            Self::Busy => 8,
            Self::Refused => 9,
            Self::NoCap => 10,
            Self::Cap { .. } => 11,
        }
    }

    /// Its place in the order that they are looked at.
    pub(crate) const fn rank(&self) -> u8 {
        match self {
            Self::ProjectForbids => 0,
            Self::NotBuilt => 1,
            Self::Strangers => 2,
            Self::RegionOff => 3,
            Self::DoesNotFit => 4,
            Self::TooOld => 5,
            Self::EndsTooSoon => 6,
            Self::Refused => 7,
            Self::NoCap => 8,
            Self::Cap { .. } => 9,
            Self::Busy => 10,
            Self::NotReachable => 11,
        }
    }
}

/// Money on an account that is lost when nobody spends it in time.
///
/// A balance without such a day is none. It is the person's own money, or nobody said when it ends, and to
/// spend it at a dearer place would save nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    pub account: String,
    /// The provider's own ID of the balance.
    pub id: String,
    /// What is left of it once the money for the account's open servers is taken away.
    pub left: Usd,
    pub expires: Timestamp,
}

impl Credit {
    /// Until when it surely counts. Providers do not all say at which hour of the last day a credit ends, so
    /// that day counts no more.
    pub(crate) fn counts_until(&self) -> Timestamp {
        let day = SignedDuration::from_hours(24).as_millis();
        let ms = i128::from(self.expires.as_millisecond());
        let start = ms.div_euclid(day) * day;
        i64::try_from(start)
            .ok()
            .and_then(|ms| Timestamp::from_millisecond(ms).ok())
            .unwrap_or(self.expires)
    }

    fn covers(&self, most: Usd, end: Timestamp) -> bool {
        self.left >= most && self.counts_until() >= end
    }
}

/// The room of the cap that has the least left for an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    /// Such as "the cap of the day".
    pub cap: String,
    pub left: Usd,
}

/// An account that has no candidate, because it was not asked or gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed {
    pub account: String,
    pub out: Out,
    /// Why, with its own cause and what helps there.
    pub why: Refusal,
}

/// Everything that is known at the moment of the choice.
#[derive(Clone, Debug, Default)]
pub struct World {
    pub candidates: Vec<Candidate>,
    pub credits: Vec<Credit>,
    /// By the account's name. One that is missing has no cap.
    pub rooms: BTreeMap<String, Room>,
    pub closed: Vec<Closed>,
}

/// What a job costs somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Costs {
    /// Nothing when the job sends traffic and nobody knows what that costs there.
    pub expected: Option<Usd>,
    /// The most that it can cost. Only this meets a cap or a credit. The traffic is in it where its price is
    /// known.
    pub most: Usd,
}

/// Why one is better than all the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    OwnServer,
    /// Of several credits that could pay, this one expires first.
    CreditExpiresFirst,
    Credit,
    Cheapest,
    OnlyOne,
    /// Somebody named the account.
    Named,
}

impl Why {
    pub const fn word(self) -> &'static str {
        match self {
            Self::OwnServer => "own-server",
            Self::CreditExpiresFirst => "credit-expires-first",
            Self::Credit => "credit",
            Self::Cheapest => "cheapest",
            Self::OnlyOne => "only-one",
            Self::Named => "named",
        }
    }
}

/// One that could run the job, with what it would cost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub candidate: Candidate,
    pub costs: Costs,
    /// The credit that pays all of it.
    pub paid_by: Option<Credit>,
}

/// One that cannot, with the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub candidate: Candidate,
    pub costs: Costs,
    pub out: Out,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub chosen: Pick,
    pub why: Why,
    /// The best that is left without the chosen type, region and account.
    pub next: Option<Pick>,
    /// What it would be if nobody had named the account. Nothing when it is the same.
    pub otherwise: Option<Pick>,
    /// The cheapest first.
    pub left_out: Vec<LeftOut>,
    /// The machines of one account stand in more than one region, so a name alone does not say which is meant.
    pub in_many_regions: bool,
}

/// Nothing can run it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoneFits {
    /// The one that it takes the least to let run after all, and of several of them the cheapest.
    pub closest: Option<LeftOut>,
    pub left_out: Vec<LeftOut>,
}
