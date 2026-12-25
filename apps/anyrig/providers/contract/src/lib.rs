//! The one interface every provider fills in. The rules about money and safety live above it and never
//! ask which provider they talk to: what a provider cannot do, it says in its [`Abilities`].

mod age;
mod billing;
mod failure;
/// Its names are taken with the module, because a bucket has links too.
pub mod link;
mod market;
pub mod names;
mod storage;
mod tool;

use std::{ffi::OsString, fmt, time::Duration};

use anyrig_types::{id::RecordId, money::Usd, server::Capacity, specs::Specs};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

pub use age::{AgeRule, Sooner};
pub use billing::{Amount, Balance, Bill, Billing, Line, LineKind, Part, Tags, Worth};
pub use failure::{Failure, FailureKind};
pub use market::{Beside, Gets, Market, Notice, PricePoint, Quota, Region, Reservation};
pub use storage::{
    Bucket, Buckets, ContainerImage, Content, Images, Kept, KeptKind, Label, Link, Object, Page,
    Registry, RegistryLogin, Way,
};
pub use tool::{Does, Tool};

/// How a server of this provider ends when nobody does anything more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnEnd {
    /// It does not. It is the person's own machine.
    Never,
    /// The provider ends it at a time given with the start.
    ByProvider,
    /// A timer inside the server turns it off, and the provider ends a server that turns itself off. Whoever
    /// has admin rights there can switch the timer off. The engine sets, reads and moves it over ssh, the same
    /// way at every provider. The provider hands [`Order::boot`] over and answers
    /// [`Provider::ends_when_off`].
    ByTimerInside,
    /// A timer inside the server asks the provider to end it, with a key that can end only this one server. So
    /// it is with a rented container, which bills on when it turns itself off. The provider brings the words
    /// for that with [`Provider::inside`] and shows with [`Provider::ends_from_inside`] that it would work.
    ByCallFromInside,
}

/// What an order's boot text has to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boot {
    /// A cloud-config of cloud-init, on a server with systemd.
    CloudConfig,
    /// A text for `sh`, which is the first process of a container without systemd.
    Shell,
}

/// Two fixed texts for `sh`, run on the server by its timer. They hold no login of the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inside {
    /// Ends with 0 only when the end below would work, and changes nothing.
    pub test: &'static str,
    /// Ends this server for good.
    pub end: &'static str,
}

/// Which ends a provider can hold, so that a wrong one is refused before a person agrees to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ends {
    /// How far ahead the end of a new server lies at least. How late the end of one that runs can still be moved
    /// is for [`Provider::moves_before`] to say.
    pub shortest: SignedDuration,
    /// How far ahead the end of a new server lies at most. `None` when there is no limit of the provider's own.
    pub longest: Option<SignedDuration>,
    /// The same for a later end of a server that runs.
    pub longest_moved: Option<SignedDuration>,
    pub step: Step,
    /// How long it may take until everything of a server is gone, once anyrig has asked for its end.
    pub takes: SignedDuration,
}

impl Ends {
    /// Every end, to the second.
    pub const ANY: Self = Self {
        shortest: SignedDuration::ZERO,
        longest: None,
        longest_moved: None,
        step: Step::OfTheClock(SignedDuration::from_secs(1)),
        takes: SignedDuration::from_mins(5),
    };
}

/// The moments at which a provider can end a server. Of two it takes the earlier one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// Every so often on the clock in UTC, such as at each full minute.
    OfTheClock(SignedDuration),
    /// Whole steps from the moment that the server begins, which only the provider knows.
    FromItsBegin {
        every: SignedDuration,
        /// The most that passes between the question and that moment. The end moves with it, so money is set
        /// aside for this time too.
        begins_within: SignedDuration,
    },
}

/// A look from inside whether the provider is about to take the server away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoticeCheck {
    /// A text for `sh`: 0 with a time in its output, 1 for no notice, and anything else for cannot tell.
    pub check: &'static str,
    pub every: Duration,
}

/// Why a server is not there any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhyGone {
    /// The provider took it back.
    TakenBack,
    /// It ended by its own end or because somebody ended it.
    Ended,
    /// With the provider's own word, where it said one.
    CannotTell(Option<String>),
}

/// What a provider can do, so that no rule above has to guess or to know its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Abilities {
    /// False for the person's own servers: anyrig neither starts nor ends them.
    pub starts_and_ends: bool,
    pub own_end: OwnEnd,
    /// The end can be moved while the server runs.
    pub end_moves: bool,
    /// After its own end something still bills, such as a disk or an address, until anyrig deletes it.
    pub bills_after_own_end: bool,
    /// A start can put the [`Keys`] on the server, so that ssh knows whom it reaches from the first
    /// connection on. Without that nobody could tell the server from another one, and none is started.
    pub takes_keys: bool,
}

/// What a server gets with its start, so that only anyrig comes in and no other server can take its place.
#[derive(Clone, PartialEq, Eq)]
pub struct Keys {
    /// The one public key that opens the server, as a line of `authorized_keys`.
    pub login: String,
    /// The private key by which the server shows who it is, as `ssh-keygen` writes one. The server has to
    /// use it before it answers ssh for the first time.
    pub host: String,
}

impl fmt::Debug for Keys {
    /// Without the private one, which would otherwise stand in a log or in the message of a failed test.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Keys");
        shown.field("login", &self.login).finish_non_exhaustive()
    }
}

/// Where ssh answers on a server, and as whom to log in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// An IP address or a name.
    pub host: String,
    pub port: u16,
    pub user: String,
}

/// One type of server that can be started in a region, with its price.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub server_type: String,
    pub region: String,
    pub capacity: Capacity,
    /// What a cap sets aside: the most that an hour can cost, in dollars.
    pub price_per_hour: Usd,
    pub specs: Specs,
    /// When the provider said all this. A price list is kept for a while.
    pub as_of: Timestamp,
    pub more: More,
}

/// What only some providers say of an offer. Nothing here is a guess: what was not said is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct More {
    /// What an hour costs right now, where that is less than the most.
    pub now_per_hour: Option<Usd>,
    /// The price of an hour in what the account really pays with, such as compute units.
    pub own_price: Option<Amount>,
    /// What still bills in an hour after the server's own end, until anyrig deletes it.
    pub after_end_per_hour: Option<Usd>,
    /// The least that a start costs, however short it is.
    pub least: Option<Usd>,
    pub traffic_out_per_gib: Option<Usd>,
    /// When the offer itself ends, such as a host that is let only until then.
    pub until: Option<Timestamp>,
    /// What the provider says of a stranger's machine, such as `verified, data center`.
    pub host: Option<String>,
    /// How many servers can come of it, where it is no type but one certain machine.
    pub most_servers: Option<u32>,
}

/// What to start.
#[derive(Clone, PartialEq, Eq)]
pub struct Order {
    /// The record's ID, set as a tag on everything that is made, so a server can be found again when the
    /// answer to its start was lost.
    pub tag: RecordId,
    pub name: String,
    /// The project it belongs to. Together with the end it goes onto the server as a tag, so that whoever
    /// looks at the account knows what it is. Nothing is ever decided by either tag.
    pub project: Option<String>,
    pub server_type: String,
    pub region: String,
    pub capacity: Capacity,
    /// When the server must have ended by itself.
    pub end: Timestamp,
    pub keys: Keys,
    /// What the server does at its first boot, in the form of [`Provider::boots_with`]: it takes the keys, and
    /// when its end sits inside it sets that one first. It goes to the server as it is. Everybody on the
    /// server may be able to read it later, so it holds no secret beyond [`Keys::host`], which the server
    /// replaces after the first connection.
    pub boot: String,
    pub wishes: Wishes,
}

/// What a start can leave to the provider. A provider that cannot do one of them refuses the start and never
/// leaves it out in silence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wishes {
    /// An image or a snapshot of this account, by the ID that [`Kept::id`] has.
    pub image: Option<String>,
    /// At least so large a disk. Where the usual one is larger, the server gets that, because its price holds it.
    pub disk_gib: Option<u32>,
    /// The most that an hour may cost where the price is a bid.
    pub bid: Option<Usd>,
    /// Whether something on this computer watches the server and ends it once it was taken back. A provider where it
    /// only [stands still](Provider::stands_still_when_taken) then starts no Spot server without that.
    pub is_watched: bool,
    /// What the person agreed to for an hour. A start that would cost more is refused, because a price can
    /// move between the question and the start.
    pub most_per_hour: Option<Usd>,
}

impl fmt::Debug for Order {
    /// Without `boot`, because the host key stands in it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Order")
            .field("tag", &self.tag)
            .field("name", &self.name)
            .field("project", &self.project)
            .field("server_type", &self.server_type)
            .field("region", &self.region)
            .field("capacity", &self.capacity)
            .field("end", &self.end)
            .field("keys", &self.keys)
            .field("wishes", &self.wishes)
            .finish_non_exhaustive()
    }
}

/// A server as the provider describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    /// The provider's own ID, never used twice. A name can be: a replacement may carry the same one. Where
    /// a provider's ID is only a path of names, the adapter adds the part that is unique.
    pub id: String,
    pub tag: Option<RecordId>,
    /// True until [`Provider::mark_proved`]. Only a pending server may be ended because its start died.
    pub pending: bool,
    /// The IDs of what the start made with it and what can stay or bill on its own: its disks, and at some
    /// providers its address. A disk that somebody attached later is none of them.
    pub parts: Vec<String>,
    /// `None` where the provider does not say it.
    pub started_at: Option<Timestamp>,
    /// What was agreed at the start, where only the provider knows it.
    pub price_per_hour: Option<Usd>,
}

/// What somebody pays for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Thing {
    Server,
    /// A disk that no server holds. It bills until somebody deletes it.
    Disk,
    Address,
    Snapshot,
    Image,
    Bucket,
    /// Something that only holds others together and may hold a server nobody sees yet.
    Group,
}

/// Something on the account that can cost money, whoever made it. It is only ever looked at: nothing here is
/// a proof, because everybody on the account can write a tag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub thing: Thing,
    pub id: String,
    pub tag: Option<RecordId>,
    /// Whether it says of itself that its start was not finished.
    pub pending: bool,
    /// What people called it, and the project that its start gave it.
    pub name: Option<String>,
    pub project: Option<String>,
    pub server_type: Option<String>,
    /// The provider's own word, such as `running` or `stopped`.
    pub state: String,
    pub started_at: Option<Timestamp>,
    /// The end that its start planned. An extension does not always change it.
    pub planned_end: Option<Timestamp>,
    pub bytes: Option<u64>,
    pub price_per_hour: Option<Usd>,
}

impl Seen {
    /// Something of which only this much is known.
    pub fn bare(thing: Thing, id: String, state: &str) -> Self {
        Self {
            thing,
            id,
            tag: None,
            pending: false,
            name: None,
            project: None,
            server_type: None,
            state: state.to_owned(),
            started_at: None,
            planned_end: None,
            bytes: None,
            price_per_hour: None,
        }
    }

    /// The things of one kind. A login that only starts servers may not list what is kept, and then one line says so:
    /// without it the list would look as if there were none, and as an error it would hide the servers.
    pub fn listed(
        thing: Thing,
        what: &str,
        answer: Result<Vec<Self>, Failure>,
    ) -> Result<Vec<Self>, Failure> {
        match answer {
            Err(why) if why.kind == FailureKind::NotAllowed => {
                let state = format!("not known: {}", names::nameless(&why.message));
                Ok(vec![Self::bare(thing, format!("all {what}"), &state)])
            }
            answer => answer,
        }
    }
}
/// A price list that was asked for so short ago still says what something costs now.
pub const MOMENT: SignedDuration = SignedDuration::from_mins(5);

/// A person reads a quote and says yes in this time, and no price of an hour ago passes for one of now.
const _: () = assert!(MOMENT.as_secs() <= 600);

/// One provider, with one account's login.
///
/// Every method reports what the provider said and decides nothing. "There is no such server" is
/// `Ok(None)` or an empty list, and only when the provider said so. No answer is a [`Failure`].
#[async_trait]
pub trait Provider: Send + Sync {
    /// The name in the config, such as `aws`.
    fn name(&self) -> &'static str;

    /// The name of the login that it uses, in the provider's own config. `None` where there is only one.
    /// Recovery leaves the servers of every other login alone, because this one cannot see them.
    fn profile(&self) -> Option<&str> {
        None
    }

    fn abilities(&self) -> Abilities;

    /// The provider's own ID of the account that the login opens right now.
    async fn account_id(&self) -> Result<String, Failure>;

    /// The types that can be started, with their prices.
    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure>;

    /// The same from the provider itself, for somebody who asks for the prices of this moment. A provider that keeps
    /// a list of its own passes it by here, and every other one has nothing to add.
    async fn offers_anew(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.offers(region).await
    }

    /// The same offers with a disk of at least so many GiB in the price, as a start from an image may need one. They
    /// may come from the adapter's own list. The usual disk stays in the price of a type where that one is larger.
    async fn offers_with_disk(&self, _region: &str, _gib: u32) -> Result<Vec<Offer>, Failure> {
        Err(self.cannot("say what a server with a disk of another size costs"))
    }

    /// What this one type costs now, which is what a person says yes to and what a start sets aside. Empty when it is
    /// not sold there. A provider that can be asked for one type alone does so. One that has only its whole list may
    /// take that from its own file while it is no older than [`MOMENT`], so that the start after a quote does not
    /// fetch all of it twice. With `disk_gib` it costs what [`Self::offers_with_disk`] says.
    async fn offers_of(
        &self,
        region: &str,
        server_type: &str,
        disk_gib: Option<u32>,
    ) -> Result<Vec<Offer>, Failure> {
        let mut offers = match disk_gib {
            None => self.offers_anew(region).await?,
            Some(gib) => self.offers_with_disk(region, gib).await?,
        };
        offers.retain(|offer| offer.server_type == server_type);
        Ok(offers)
    }

    /// Starts one server, tagged and marked as pending. [`Failure::may_have_happened`] says whether a
    /// server may exist after an error.
    async fn start(&self, order: &Order) -> Result<Machine, Failure>;

    /// Whether this login may start such a server and has everything for it, as far as the provider can tell
    /// without starting one. The refusal names every reason that could be found at once.
    async fn may_start(&self, _order: &Order) -> Result<(), Vec<Failure>> {
        Err(vec![self.cannot("try a start without starting a server")])
    }

    /// The type to try a start with when a person has named none: a small one that is sold nearly everywhere.
    fn usual_type(&self) -> Option<&'static str> {
        None
    }

    /// Everything in this region that can cost money, whoever made it. It changes nothing.
    async fn everything(&self, _region: &str) -> Result<Vec<Seen>, Failure> {
        Err(self.cannot("list everything on the account"))
    }

    /// Every running server with this tag in this region. A tag is a text that others can copy, so a match
    /// alone never proves whose server it is.
    async fn find(&self, tag: &RecordId, region: &str) -> Result<Vec<Machine>, Failure>;

    /// Whether a start with this tag can still bring a server that [`Provider::find`] does not show yet, because
    /// the provider has not finished with it. A record closes only when this says no, so a provider that cannot
    /// tell fails or says yes, until enough time has passed that none can come any more.
    async fn may_still_come(&self, _tag: &RecordId, _region: &str) -> Result<bool, Failure> {
        Ok(false)
    }

    /// The server with exactly this ID, while it runs.
    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure>;

    /// Where ssh answers on this server. `None` while it has no address yet.
    async fn address(&self, id: &str) -> Result<Option<Address>, Failure>;

    /// Whether a server that runs can get another address. Then it is asked for again before each new connection.
    fn address_moves(&self) -> bool {
        false
    }

    /// With [`OwnEnd::ByProvider`]: reads back when the provider will end the server. `None` when no end is
    /// set. It never repeats what anyrig asked for.
    async fn prove_end(&self, _id: &str) -> Result<Option<Timestamp>, Failure> {
        Err(self.cannot("say when a server ends"))
    }

    /// With [`OwnEnd::ByProvider`]: asks for another end. Whether it was set is for [`Provider::prove_end`]
    /// to say.
    async fn move_end(&self, _id: &str, _end: Timestamp) -> Result<(), Failure> {
        Err(self.cannot("move a server's end"))
    }

    /// With [`OwnEnd::ByTimerInside`]: true only when the provider shows that a server which turns itself off
    /// is ended for good, and that every one of these parts goes with it.
    async fn ends_when_off(&self, _id: &str, _parts: &[String]) -> Result<bool, Failure> {
        Err(self.cannot("end a server that turns itself off"))
    }

    /// What the timer on the server runs with [`OwnEnd::ByCallFromInside`].
    fn inside(&self) -> Option<Inside> {
        None
    }

    /// With [`OwnEnd::ByCallFromInside`]: true only when the provider shows that this server runs and that a call
    /// from inside ends it for good.
    async fn ends_from_inside(&self, _id: &str) -> Result<bool, Failure> {
        Err(self.cannot("end a server from inside"))
    }

    /// Refuses when the server cannot last until this end, as far as the provider can tell: its host is let only
    /// until before, the account may not let a server run so long, or its money does not reach. Then its own end
    /// would never come, because a server that was only stopped has no timer any more and may still bill for
    /// its disk. It is asked before an end is moved. A provider without a limit of its own always says yes.
    ///
    /// It also refuses when an hour costs more than `most`, which is what was agreed to, where only the provider
    /// knows the price of a server. The answer to a start may not have said it.
    async fn lasts_until(&self, _id: &str, _end: Timestamp, _most: Usd) -> Result<(), Failure> {
        Ok(())
    }

    /// Writes down at the provider that the server may run until this later end. It comes before an end inside the
    /// server is moved, so what stands there is never too early. Only a provider that adds up what all servers of
    /// the account will cost has a use for it.
    async fn note_end(&self, _id: &str, _end: Timestamp) -> Result<(), Failure> {
        Ok(())
    }

    fn boots_with(&self) -> Boot {
        Boot::CloudConfig
    }

    fn ends(&self) -> Ends {
        Ends::ANY
    }

    /// How long before a server's end that end can still be moved. Closer to it the provider would take the
    /// change too late, so it is refused before a person agrees to it.
    fn moves_before(&self) -> SignedDuration {
        SignedDuration::ZERO
    }

    /// How long a price list may be kept.
    fn offers_stay(&self) -> SignedDuration {
        SignedDuration::from_hours(24)
    }

    /// Whether its machines belong to strangers, who could read what lies on them. A person is told before the
    /// first copy goes there.
    fn is_strangers_machine(&self) -> bool {
        false
    }

    /// What tells a Spot server that the provider is about to take it back. Nothing where it gives no warning, and
    /// then a person is told so before they agree.
    fn notice_check(&self) -> Option<NoticeCheck> {
        None
    }

    /// Whether a Spot server that was taken back only stands still: its disk bills on, and nothing on it can end it
    /// any more. One starts only while the background service of this computer runs, which ends it then.
    fn stands_still_when_taken(&self) -> bool {
        false
    }

    async fn why_gone(&self, _id: &str) -> Result<WhyGone, Failure> {
        Ok(WhyGone::CannotTell(None))
    }

    /// These servers, while they run, in as few calls as the provider allows. One that is missing in the answer
    /// is not there.
    async fn look_many(&self, _region: &str, ids: &[String]) -> Result<Vec<Machine>, Failure> {
        let mut found = Vec::new();
        for id in ids {
            found.extend(self.look(id).await?);
        }
        Ok(found)
    }

    /// Takes the pending mark off, once every proof has passed.
    async fn mark_proved(&self, id: &str) -> Result<(), Failure>;

    /// Ends the server and deletes these parts, by their exact IDs and nothing else. It returns when the
    /// provider has accepted that. Ending what is already gone succeeds.
    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure>;

    /// True only when the provider says that this ID and every one of these parts are gone. `since` is when
    /// the server was started, or asked for: where a new server can take a while to show, "there is none"
    /// says nothing soon after that.
    async fn is_gone(&self, id: &str, parts: &[String], since: Timestamp) -> Result<bool, Failure>;

    /// The provider's own command line with this login, in this region or in the login's own one. `None` where
    /// there is no such program.
    fn tool(&self, _region: Option<&str>) -> Option<Tool> {
        None
    }

    /// What these words for that program do.
    fn does(&self, _words: &[OsString]) -> Does {
        Does::CannotTell
    }

    /// What the account has left and what it cost. `None` where the provider tells neither.
    fn billing(&self) -> Option<&dyn Billing> {
        None
    }

    /// Regions, quotas, reservations and prices over time.
    fn market(&self) -> Option<&dyn Market> {
        None
    }

    fn buckets(&self) -> Option<&dyn Buckets> {
        None
    }

    fn images(&self) -> Option<&dyn Images> {
        None
    }

    fn registry(&self) -> Option<&dyn Registry> {
        None
    }

    /// The way to work on this machine where ssh reaches none of the provider's. `None` when ssh is the way in.
    async fn link(&self, _id: &str) -> Result<Option<Box<dyn link::Link>>, Failure> {
        Ok(None)
    }

    fn identity(&self) -> link::Identity {
        link::Identity::HostKey
    }

    fn limits(&self) -> link::Limits {
        link::Limits::default()
    }

    fn sign_in(&self) -> Option<link::SignIn> {
        None
    }

    /// The sign of a block that stops every start on this account. It asks nothing that could make a block worse.
    async fn blocked(&self) -> Result<Option<link::Blocked>, Failure> {
        Ok(None)
    }

    /// Takes away exactly this sign, for a person who has looked at the account. When another one has come since then,
    /// both stay and it refuses.
    async fn unblock(&self, _seen: &link::Blocked) -> Result<(), Failure> {
        Err(self.cannot("tell of a block"))
    }

    /// The refusal of a call that this provider's [`Abilities`] rule out.
    fn cannot(&self, what: &str) -> Failure {
        Failure::new(
            FailureKind::Unsupported,
            format!("{} cannot {what}", self.name()),
        )
    }
}
