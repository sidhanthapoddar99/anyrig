//! Where a job runs best. First comes what the account pays for already, then credits that expire soonest, then the
//! lowest price.
//!
//! It is given everything and asks nobody, so each case is a test. It reads no clock and names no provider.

mod order;
mod reason;

use std::collections::BTreeMap;

use anyrig_types::{
    cause::Refusal,
    money::Usd,
    server::{Capacity, Sends},
    specs::{Arch, Specs},
};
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
    /// The account that has to pay, when somebody named one.
    pub account: Option<Named>,
    pub capacity: Allowed,
    /// The job runs near a region that the person named, so the way there breaks a tie.
    pub is_near: bool,
    pub start: Timestamp,
    pub end: Timestamp,
    /// How many servers of one kind start together. Every cost here is for all of them.
    pub servers: u32,
    /// How many of them will do, so a limit that leaves room for these does not stop it.
    pub at_least: u32,
    /// How much each server sends to the internet, when somebody said it.
    pub traffic_out_gib: Option<u64>,
    /// What the saves of each server can send to their buckets. It costs nothing where the bucket lies.
    pub sends: Vec<Sends>,
    /// What the servers start from. Nothing for the provider's plain system.
    pub from: Option<Source>,
}

impl Job {
    /// Whether something like this certainly has what the job needs. A type that a person named may leave its
    /// processor unsaid, because the start itself finds out whether the image runs there.
    fn fits(&self, one: &Candidate) -> bool {
        let needs = self.from.as_ref().and_then(|from| from.arch);
        let has_arch = match (needs, one.specs.arch) {
            (None, _) => true,
            (Some(needs), Some(has)) => needs == has,
            (Some(_), None) => self.server_type.is_some(),
        };
        has_arch && self.need.fits(&one.specs, one.price_per_hour)
    }
}

/// The image or snapshot that the servers of a job start from. It lies in one region of one account, and nothing
/// anywhere else can start from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// Such as `image ml-base`.
    pub called: String,
    /// Whose it is, such as `account work`.
    pub owner: String,
    pub region: String,
    /// The one processor that it runs on, where that is known.
    pub arch: Option<Arch>,
    /// The least disk that a server needs for it.
    pub disk_gib: Option<u32>,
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

/// A type at an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub account: String,
    pub provider: String,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
}

/// What the account pays for already and nobody uses, such as a reservation with a free place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paid {
    /// The provider's own word, such as `capacity reservation`.
    pub kind: String,
    pub id: String,
    /// So many servers certainly get it.
    pub places: u32,
}

/// The quota of a provider that has the least room for a type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quota {
    pub name: String,
    /// So many servers more have room.
    pub fits: u64,
}

/// Something that could run the job. What nobody knows of it is `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub place: Place,
    pub specs: Specs,
    /// The most that an hour can cost. This is what a cap sets aside. Nothing when nobody knows it, and then it is
    /// never chosen, because a zero would win every time.
    pub price_per_hour: Option<Usd>,
    /// What an hour costs at this moment, where that is less. Nothing for a Spot server means that nobody knows it.
    pub now_per_hour: Option<Usd>,
    /// Whether its provider says beforehand that it takes a Spot server back.
    pub gives_notice: bool,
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
    /// How many servers can come of it, where it is one certain machine.
    pub most_servers: Option<u32>,
    /// What the account pays for already and has free places for this type.
    pub paid: Option<Paid>,
    /// Nothing when no quota limits it, or when nobody knows how much room there is. The provider decides then.
    pub quota: Option<Quota>,
    /// Nobody can log in there with ssh, and the provider may end it whenever it wants.
    pub is_session: bool,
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
    /// It gives sessions and no servers, and nobody named it.
    Session,
    /// The image that the job starts from lies in another account.
    ImageElsewhere,
    /// The account has not turned the region on.
    RegionOff,
    /// It is not certain to have what the job needs.
    DoesNotFit,
    /// It is not sold with a disk of so many GiB, which the image of the job needs.
    NoSuchDisk(u32),
    /// A Spot server that is taken back only stands still there, and nothing would end it, because the background
    /// service does not run.
    NeedsService,
    /// The provider gave no answer, and nothing is kept from before.
    NoAnswer,
    /// Its price is old, because the provider did not answer.
    TooOld,
    /// Nobody knows what it costs in dollars.
    NoPrice,
    EndsTooSoon,
    /// It is one certain machine, and the job asks for more servers.
    OnlySoMany(u32),
    /// The provider lets the account have no more of it.
    QuotaFull(Quota),
    /// Every start there is refused, such as when nobody can tell what is left of a cap.
    Refused,
    /// No cap on spending covers the account, and a start asks for one first.
    NoCap,
    Cap {
        cap: String,
        left: Usd,
    },
}

impl Out {
    /// The word for a program.
    pub const fn word(&self) -> &'static str {
        match self {
            Self::ProjectForbids => "project-forbids",
            Self::NotBuilt => "not-built",
            Self::Strangers => "strangers",
            Self::Session => "session",
            Self::ImageElsewhere => "image-elsewhere",
            Self::RegionOff => "region-off",
            Self::DoesNotFit => "does-not-fit",
            Self::NoSuchDisk(_) => "no-such-disk",
            Self::NeedsService => "needs-service",
            Self::NoAnswer => "no-answer",
            Self::TooOld => "too-old",
            Self::NoPrice => "no-price",
            Self::EndsTooSoon => "ends-too-soon",
            Self::OnlySoMany(_) => "only-so-many",
            Self::QuotaFull(_) => "quota-full",
            Self::Refused => "refused",
            Self::NoCap => "no-cap",
            Self::Cap { .. } => "cap",
        }
    }

    /// How little it would take to let it run after all. A person hears of the closest one when nothing fits, and
    /// more room under a cap is easier to give than another machine.
    pub(crate) const fn closeness(&self) -> u8 {
        match self {
            Self::ImageElsewhere => 0,
            Self::ProjectForbids => 1,
            Self::NotBuilt => 2,
            Self::RegionOff => 3,
            Self::Strangers | Self::Session => 4,
            Self::DoesNotFit | Self::NoSuchDisk(_) => 5,
            Self::NoAnswer | Self::TooOld => 6,
            Self::NoPrice => 7,
            Self::EndsTooSoon | Self::OnlySoMany(_) | Self::NeedsService => 8,
            Self::QuotaFull(_) => 9,
            Self::Refused => 10,
            Self::NoCap => 11,
            Self::Cap { .. } => 12,
        }
    }

    /// Its place in the order that they are looked at.
    pub(crate) const fn rank(&self) -> u8 {
        match self {
            Self::ProjectForbids => 0,
            Self::NotBuilt => 1,
            Self::ImageElsewhere | Self::Strangers | Self::Session => 2,
            Self::RegionOff => 3,
            Self::DoesNotFit | Self::NoSuchDisk(_) | Self::NeedsService => 4,
            Self::NoAnswer | Self::TooOld => 5,
            Self::NoPrice => 6,
            Self::EndsTooSoon => 7,
            Self::OnlySoMany(_) => 8,
            Self::QuotaFull(_) => 9,
            Self::Refused => 10,
            Self::NoCap => 11,
            Self::Cap { .. } => 12,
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

impl Candidate {
    /// Whether it has what the job needs, at a price that is known and new.
    pub fn could_run(&self, job: &Job) -> bool {
        let is_its = |name: &String| *name == self.place.server_type;
        self.barred.is_none()
            && job.capacity.takes(self.place.capacity)
            && job.server_type.as_ref().is_none_or(is_its)
            && self.price_per_hour.is_some()
            && job.fits(self)
    }

    pub(crate) fn is_spot(&self) -> bool {
        self.place.capacity == Capacity::Spot
    }

    /// What is paid for already, when all servers of the job get a place in it.
    pub(crate) fn paid_for(&self, job: &Job) -> Option<&Paid> {
        let its = self.paid.as_ref();
        its.filter(|its| its.places >= job.servers.max(1))
    }
}

/// What a job costs somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Costs {
    /// What it adds to the bill. Nothing when nobody knows the price, also when that is only the price of the traffic
    /// that the job sends, or the one of a Spot server at this moment.
    pub expected: Option<Usd>,
    /// The most that it can cost. Only this meets a cap or a credit, so what is paid for already is in it. The traffic
    /// is in it where its price is known.
    pub most: Usd,
}

/// Why one is better than all the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It has a free place in what the account pays for already.
    PaidAlready,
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
            Self::PaidAlready => "paid-already",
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
    /// What the account pays for already and all servers of the job get.
    pub paid: Option<Paid>,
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
    /// The chosen Spot server may be gone by the start, and then the same machine on demand is the best of all that
    /// are left on demand. So it can stand in without another choice.
    pub falls_back: bool,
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
    pub closest: Option<Box<LeftOut>>,
    pub left_out: Vec<LeftOut>,
}
