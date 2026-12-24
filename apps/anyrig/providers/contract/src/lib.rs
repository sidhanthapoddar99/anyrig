//! The one interface every provider fills in. The rules about money and safety live above it and never
//! ask which provider they talk to: what a provider cannot do, it says in its [`Abilities`].

mod failure;

use std::fmt;

use anyrig_types::{id::RecordId, money::Usd, server::Capacity};
use async_trait::async_trait;
use jiff::Timestamp;

pub use failure::{Failure, FailureKind};

/// How a server of this provider ends when nobody does anything more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnEnd {
    /// It does not. It is the person's own machine.
    Never,
    /// The provider ends it at a time given with the start.
    ByProvider,
    /// A timer inside the server ends it. Whoever has admin rights there can switch it off.
    ByTimerInside,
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub server_type: String,
    pub region: String,
    pub capacity: Capacity,
    pub price_per_hour: Usd,
}

/// What to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    /// The record's ID, set as a tag on everything that is made, so a server can be found again when the
    /// answer to its start was lost.
    pub tag: RecordId,
    pub name: String,
    pub server_type: String,
    pub region: String,
    pub capacity: Capacity,
    /// When the server must have ended by itself.
    pub end: Timestamp,
    pub keys: Keys,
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
    pub started_at: Timestamp,
}

/// One provider, with one account's login.
///
/// Every method reports what the provider said and decides nothing. "There is no such server" is
/// `Ok(None)` or an empty list, and only when the provider said so. No answer is a [`Failure`].
#[async_trait]
pub trait Provider: Send + Sync {
    /// The name in the config, such as `aws`.
    fn name(&self) -> &'static str;

    fn abilities(&self) -> Abilities;

    /// The provider's own ID of the account that the login opens right now.
    async fn account_id(&self) -> Result<String, Failure>;

    /// The types that can be started, with their prices.
    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure>;

    /// Starts one server, tagged and marked as pending. [`Failure::may_have_happened`] says whether a
    /// server may exist after an error.
    async fn start(&self, order: &Order) -> Result<Machine, Failure>;

    /// Every running server with this tag. A tag is a text that others can copy, so a match alone never
    /// proves whose server it is.
    async fn find(&self, tag: &RecordId) -> Result<Vec<Machine>, Failure>;

    /// The server with exactly this ID, while it runs.
    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure>;

    /// Where ssh answers on this server. `None` while it has no address yet.
    async fn address(&self, id: &str) -> Result<Option<Address>, Failure>;

    /// Reads back, from the server or its provider, when it will end by itself. `None` when no end is
    /// set. It never repeats what anyrig asked for.
    async fn prove_end(&self, id: &str) -> Result<Option<Timestamp>, Failure>;

    /// Asks for another end. Whether it was set is for [`Provider::prove_end`] to say.
    async fn move_end(&self, id: &str, end: Timestamp) -> Result<(), Failure>;

    /// Takes the pending mark off, once every proof has passed.
    async fn mark_proved(&self, id: &str) -> Result<(), Failure>;

    /// Ends the server and deletes these parts, by their exact IDs and nothing else. It returns when the
    /// provider has accepted that. Ending what is already gone succeeds.
    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure>;

    /// True only when the provider says that this ID and every one of these parts are gone.
    async fn is_gone(&self, id: &str, parts: &[String]) -> Result<bool, Failure>;
}
