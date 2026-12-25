//! What every face shows. The command line, the terminal UI and the web app draw from these and work out
//! no cost of their own, so they never show two numbers for one thing.

mod kept;

use std::collections::BTreeMap;

use anyrig_config::{Field, Project, Setting};
use anyrig_types::{
    cause::Refusal,
    id::{NodeId, RecordId},
    money::Usd,
    record::{CopyOutcome, Direction, EndedBy},
    server::{Capacity, Group, ServerState, Taking},
    specs::Specs,
    units::OwnPrice,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

pub use kept::KeptView;

use crate::standing::OwnState;

/// Everything, read at one moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Snapshot {
    #[schemars(with = "String")]
    pub read_at: Timestamp,
    pub computer: Computer,
    /// Those that may still bill come first, the one that ends soonest on top. Then the past ones, newest
    /// first.
    pub servers: Vec<ServerView>,
    /// How many may still bill. It counts those too whose record cannot be read or was lost. They are not in
    /// `servers`, and each is one of the `problems`.
    pub open_servers: usize,
    /// The servers that belong together, the group that ends soonest on top. A group whose servers are all gone
    /// is none any more.
    pub groups: Vec<GroupView>,
    /// Newest first.
    pub runs: Vec<RunView>,
    /// Newest first.
    pub copies: Vec<CopyView>,
    /// Buckets, snapshots and images. Those that still bill come first, the one whose date comes next on top. Then
    /// the past ones, newest first. One whose record cannot be read is one of the `problems`.
    pub kept: Vec<KeptView>,
    pub spending: Spending,
    /// All accounts together first, then each account in the order of the config: its day, then its month. Last
    /// the day of the project file, when it sets a cap.
    pub limits: Vec<Limit>,
    /// How much of each cap in units is taken, such as compute units. Only accounts that have or use some.
    pub units: Vec<UnitsLimit>,
    pub providers: Vec<ProviderView>,
    pub accounts: Vec<AccountView>,
    pub own_servers: Vec<OwnServerView>,
    pub settings: Settings,
    /// The project file that is in force in the folder where this anyrig was started.
    pub project: Option<Project>,
    pub service: ServiceView,
    /// What needs a person. Empty when all is well.
    pub problems: Vec<Problem>,
    /// What is worth a word although nothing is wrong, such as a credit that expires or a server that does nothing.
    pub notices: Vec<Notice>,
}

/// Something that is worth a word, and what a person can do about it. It has no cause and no exit code, because
/// nothing is wrong.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Notice {
    /// The same for as long as it is about the same thing, so that nobody is told twice.
    pub id: String,
    /// It has no full stop at its end.
    pub message: String,
    /// What to do about it, or where more of it stands.
    pub fix: String,
    /// The account's name in the config, when it is about one.
    pub account: Option<String>,
    /// The server it is about, when it is one of `servers`.
    pub server: Option<RecordId>,
    /// The page with more about it, such as `spending/credits`, when that is not the server's own.
    pub page: Option<String>,
    /// Since when it is so, when that is known.
    #[schemars(with = "Option<String>")]
    pub since: Option<Timestamp>,
}

/// Something that needs a person, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Problem {
    #[serde(flatten)]
    pub refusal: Refusal,
    /// The server it is about, when it is one of `servers`.
    pub server: Option<RecordId>,
}

/// The background service of this home, which watches the open servers while no terminal is open.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ServiceView {
    pub runs: bool,
    /// The same in words, and why it does not run.
    pub says: String,
    /// What a person should know: servers are open and it does not run.
    pub note: Option<String>,
    pub process: Option<u32>,
    pub version: Option<String>,
    #[schemars(with = "Option<String>")]
    pub started_at: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub ended_at: Option<Timestamp>,
    /// Where it serves the web page, while it does.
    pub page: Option<String>,
    /// The file with what it did.
    pub log: String,
    pub work: Vec<WorkView>,
}

/// One kind of work that the service does again and again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct WorkView {
    pub title: String,
    #[schemars(with = "Option<String>")]
    pub last: Option<Timestamp>,
    /// Nothing while there is nothing to do or the service does not run.
    #[schemars(with = "Option<String>")]
    pub next: Option<Timestamp>,
    /// What came of it.
    pub says: String,
    pub is_well: bool,
}

/// This computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Computer {
    /// Made from its public key, so it stays the same when the name or the address changes.
    pub id: NodeId,
    pub name: String,
    /// Such as `linux` and `x86_64`.
    pub system: String,
    pub processor: String,
    pub version: String,
    /// A newer release that the last look found.
    pub newer: Option<String>,
    pub home: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ServerView {
    pub id: RecordId,
    pub name: String,
    pub description: String,
    pub project: Option<String>,
    pub labels: BTreeMap<String, String>,
    pub provider: String,
    /// The account's name in the config, and nothing when it stands there no more.
    pub account: Option<String>,
    pub profile: String,
    pub account_id: String,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    pub state: ServerState,
    /// True until the provider says that it is gone. It may still bill.
    pub open: bool,
    pub provider_id: Option<String>,
    pub price_per_hour: Usd,
    /// The same hour in the unit that the account really pays with, and what one of it counted as at the start.
    /// Nothing where the account pays in dollars.
    pub own_price: Option<OwnPrice>,
    /// The price in words. Dollars that come from units never stand anywhere without them.
    pub price: String,
    #[schemars(with = "String")]
    pub created_at: Timestamp,
    #[schemars(with = "Option<String>")]
    pub started_at: Option<Timestamp>,
    /// When it ends by itself, as the server or its provider was read back to hold.
    #[schemars(with = "Option<String>")]
    pub proved_end: Option<Timestamp>,
    /// The latest end that money is reserved for.
    #[schemars(with = "String")]
    pub reserved_end: Timestamp,
    #[schemars(with = "Option<String>")]
    pub gone_at: Option<Timestamp>,
    /// It was found gone, and nobody here ended it or saw it go. `gone_at` is then the latest that it can have been, and
    /// before its end it means that something else ended it.
    pub is_end_unknown: bool,
    /// Whether ssh reaches it. Without that there is no shell on it, and everything else works as always.
    pub has_ssh: bool,
    /// Since when its provider does not show that it runs, although it can end itself only while it does. Its disk
    /// may bill on.
    #[schemars(with = "Option<String>")]
    pub not_running_since: Option<Timestamp>,
    /// Its price right now, and what is known of its provider taking it back.
    #[serde(skip_serializing_if = "Taking::is_empty")]
    pub taking: Taking,
    /// anyrig's own count, never too low, and never for less than an hour. Nothing when it cannot be told.
    pub cost_so_far: Option<Usd>,
    /// The same in words, with the units that it used. Nothing when it cannot be told.
    pub cost: Option<String>,
    /// What is reserved for it until its end.
    pub most_it_can_cost: Option<Usd>,
    /// The part of it that is still set aside, because it is not spent yet. Nothing for a server that is
    /// gone. Nothing for an open one means that it cannot be told.
    pub still_reserved: Option<Usd>,
    /// The computer that asked for it, and whether that is this one.
    pub requester: NodeId,
    pub mine: bool,
    /// Why it ran there, when anyrig chose the place. The prices and the credits of that day are gone later.
    pub chosen_because: Option<String>,
    /// The servers that were asked for with it. Nothing for one that was asked for alone.
    pub group: Option<Group>,
    /// Whether a job started it, and ends it once its work is done.
    pub is_of_a_job: bool,
}

/// The servers with one value of the label `group`, of which one at least may still bill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct GroupView {
    /// The value of the label.
    pub name: String,
    /// Those that may still bill, and those that were asked for together with one of them and are gone. First to
    /// last, as they were asked for.
    pub servers: Vec<RecordId>,
    /// How many of them may still bill.
    pub open_servers: usize,
    /// How many were asked for. Nothing when they do not all come from one request.
    pub asked: Option<u32>,
    /// What those that may still bill cost together.
    pub price_per_hour: Usd,
    /// What all of them cost until now. Nothing when that cannot be told for one of them.
    pub cost_so_far: Option<Usd>,
    /// The most that all of them can cost until their ends. Nothing when that cannot be told for one of them.
    pub most_it_can_cost: Option<Usd>,
    /// When the first of them ends that may still bill.
    #[schemars(with = "String")]
    pub first_end: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RunView {
    pub id: RecordId,
    pub server: RecordId,
    pub server_name: Option<String>,
    pub project: Option<String>,
    pub name: String,
    pub command: Vec<String>,
    /// The folder on the server that it ran in. Nothing for the user's home there.
    pub folder: Option<String>,
    #[schemars(with = "String")]
    pub started_at: Timestamp,
    #[schemars(with = "Option<String>")]
    pub ended_at: Option<Timestamp>,
    pub exit_code: Option<i32>,
    /// The word of the server's provider, and `own` for one of the person's own servers.
    pub provider: String,
    /// The computer that asked for it.
    pub requester: NodeId,
    /// When the server ends it, because somebody gave it a limit.
    #[schemars(with = "Option<String>")]
    pub ends_at: Option<Timestamp>,
    /// Why it ended, when it did not end by itself.
    pub ended_by: Option<EndedBy>,
    /// Nobody follows it any more, and it may still run on the person's own server.
    pub may_still_run: bool,
    /// What it cost on an own server, by the price that the person set. No provider bills it. Nothing when that
    /// is not known, and on a rented server, whose cost stands with the server.
    pub cost: Option<Usd>,
    /// The files on this computer with what it printed. Nothing when they are not here.
    pub stdout: Option<String>,
    pub stderr: Option<String>,
    /// Whether there are samples of what its server did meanwhile.
    pub is_sampled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CopyView {
    pub id: RecordId,
    pub server: RecordId,
    pub server_name: Option<String>,
    pub project: Option<String>,
    pub direction: Direction,
    pub from: String,
    pub to: String,
    /// How many files were copied. Links count too, and folders do not.
    pub files: Option<u64>,
    pub bytes: Option<u64>,
    /// How it ended. Nothing while it goes on.
    pub outcome: Option<CopyOutcome>,
    #[schemars(with = "String")]
    pub started_at: Timestamp,
    #[schemars(with = "Option<String>")]
    pub ended_at: Option<Timestamp>,
}

/// What it cost. A day and a month begin at midnight in this computer's time zone. A cap counts its day
/// otherwise, so hold a cap only against its own row in `limits`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Spending {
    pub zone: String,
    pub today: Usd,
    pub month: Usd,
    /// Every server that may still bill, together, per hour.
    pub per_hour: Usd,
    /// Set aside for the open servers and not spent yet.
    pub still_reserved: Usd,
    /// What buckets, snapshots and images cost this month until now, and in a whole month at their size of now. The
    /// first is part of `month`.
    pub kept_month: Usd,
    pub kept_per_month: Usd,
    /// Something kept cannot be read here, so both can be more than that.
    pub kept_at_least: bool,
    /// The last 30 days, oldest first, today last.
    pub days: Vec<Day>,
    /// This month, the most expensive first.
    pub by_account: Vec<Share>,
    pub by_project: Vec<Share>,
    /// True when the cost of some server cannot be told, or when its record was lost. The sums are then the least it can be.
    pub at_least: bool,
    /// True when an open server, or what is set aside for one, cannot be read or was lost. `per_hour` and
    /// `still_reserved` are then the least they can be.
    pub open_at_least: bool,
}

/// One cap that a person can set, and how much of it is taken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Limit {
    /// The account's name in the config, or nothing for all accounts together.
    pub account: Option<String>,
    /// The project whose own file sets this cap. It counts the project's servers in all accounts.
    pub project: Option<String>,
    pub span: Span,
    /// Nothing when none is set.
    pub cap: Option<Usd>,
    pub used: Usd,
    /// Set aside for the open servers and not spent yet.
    pub reserved: Usd,
    /// What a new server may still cost. Nothing without a cap, and nothing when `at_least` is true.
    pub left: Option<Usd>,
    /// True when more may be taken of it than anyrig can tell. `used` and `reserved` are then the least they
    /// can be.
    pub at_least: bool,
}

/// How much of an account's own unit is taken this month. The amounts are written as every screen shows them, such
/// as `1,520` or `12.5`, and are never added to dollars.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct UnitsLimit {
    /// The account's name in the config.
    pub account: String,
    /// Such as `compute units`. Nothing while no server of the account has shown its unit.
    pub unit: Option<String>,
    /// Nothing when none is set.
    pub cap: Option<String>,
    pub used: String,
    /// Set aside for the open servers and not used yet.
    pub reserved: String,
    /// What a new server may still use. Nothing without a cap, and nothing when `at_least` is true.
    pub left: Option<String>,
    /// True when a server hides what it used. `used` and `reserved` are then the least they can be.
    pub at_least: bool,
}

/// The time a cap counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Span {
    /// The last 24 hours, so not since midnight.
    Day,
    /// Since the first of this month.
    Month,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Day {
    /// Such as `2026-12-25`.
    pub date: String,
    pub cost: Usd,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Share {
    /// Empty for what has no project.
    pub name: String,
    pub servers: usize,
    pub seconds: u64,
    pub cost: Usd,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ProviderView {
    /// The word in the config, such as `aws`.
    pub name: String,
    pub title: String,
    /// Whether this version of anyrig can use it.
    pub built: bool,
    /// Whether a server was started and ended there on a real account. Without it only a stand-in on a test's
    /// own computer has answered so far.
    pub tried: bool,
}

/// An account in the config.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct AccountView {
    pub name: String,
    pub provider: String,
    pub profile: String,
    pub region: Option<String>,
    /// Whether it pays when nobody names one.
    pub default: bool,
    pub today: Usd,
    pub month: Usd,
    /// Those too whose record cannot be read or was lost.
    pub open_servers: usize,
}

/// One of the person's own servers. anyrig never starts or ends it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct OwnServerView {
    /// The ID of its record. Nothing before somebody confirmed its host key.
    pub id: Option<RecordId>,
    pub name: String,
    pub state: OwnState,
    /// The command that a person types next, such as the one that confirms its host key. Nothing when all is
    /// well. No screen does it for them, because a host key has to be compared.
    pub next: Option<String>,
    /// Where it answers, as config.toml says. Nothing when it stands there no more.
    pub ssh: Option<String>,
    pub description: String,
    /// What an hour costs the person. Nothing when they set none, and then it is free.
    pub price_per_hour: Option<Usd>,
    /// The confirmed host key, as people compare it.
    pub host_key_fingerprint: Option<String>,
    /// When it was last asked how it is.
    #[schemars(with = "Option<String>")]
    pub asked_at: Option<Timestamp>,
    /// When it last answered that. All facts below are from then, and each is nothing when it is not known.
    #[schemars(with = "Option<String>")]
    pub checked_at: Option<Timestamp>,
    pub system: Option<String>,
    pub specs: Option<Specs>,
    /// The same as a person reads it.
    pub has: Option<String>,
    pub free_memory_mib: Option<u64>,
    pub free_disk_mib: Option<u64>,
    /// How many processes wanted to run at once over the last minute, in hundredths.
    pub load_percent: Option<u64>,
    /// Tools that a copy or a run needs and that are not there.
    pub tools_missing: Option<Vec<String>>,
    /// How far its clock is ahead of this computer's.
    pub clock_off_seconds: Option<i64>,
    /// The folder there under which anyrig works.
    pub folder: Option<String>,
    /// The own server through which it is reached.
    pub via: Option<String>,
    /// The program through which it is reached.
    pub tunnel: Option<String>,
    /// Commands of anyrig that are open on it.
    pub open_runs: usize,
    /// How long at least one command of anyrig ran on it, over all time. Nothing when it is not known.
    pub seconds_used: Option<u64>,
    /// What that time cost by the person's own price. It is in no total and in no cap.
    pub cost: Option<Usd>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Settings {
    /// The file a person edits. It need not exist.
    pub file: String,
    /// Those that a screen can change.
    pub fields: Vec<SettingView>,
    /// Every value that counts now, accounts and own servers included.
    pub in_force: Vec<Setting>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct SettingView {
    #[serde(flatten)]
    pub field: Field,
    pub value: serde_json::Value,
    pub default: serde_json::Value,
    /// The line in the file, or nothing when it is anyrig's default.
    pub line: Option<usize>,
}
