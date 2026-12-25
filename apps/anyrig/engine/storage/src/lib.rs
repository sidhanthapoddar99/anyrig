//! Buckets, snapshots, images and registries: what is kept at a provider after a server is gone.
//!
//! The rules are those of a server:
//! - A record with its money is written before the provider is asked, and it closes only when the provider says
//!   that this exact thing is gone.
//! - A proof on this computer names what may be deleted. A tag, a name or a date on the account proves nothing.
//! - "I could not find out" is an error, and never "it is gone".
//!
//! Three things differ. Nothing here ends by itself, so each thing has a date at which anyrig deletes it, and the
//! caps count it until it is gone. A bucket for files is never deleted by its date, because what lies in it may
//! exist nowhere else. And no bucket is ever used that others could read.

mod copy;
mod date;
mod delete;
mod image;
mod make;
mod ready;
mod recover;
mod registry;
mod saves;
mod seen;
mod size;
mod thing;

use anyrig_base::{clock::Clock, home::Home, lock::Lock};
use anyrig_caps::{Ahead, Book, Room};
use anyrig_config::Config;
use anyrig_provider_contract::Provider;
use anyrig_store::{Change, Records, Row, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    kept::{GIB, Kept, What},
    money::Usd,
    record::{Body, Record},
};
use jiff::{SignedDuration, tz::TimeZone};

pub use copy::{Copied, Copying, Leaves, Tell, Traffic};
pub use date::{DAYS, by_default, latest};
pub use image::{SETUP, recipe_hash};
pub use make::{Ask, Quote, can_keep_disk};
pub use recover::{Outcome, Recovered};
pub use registry::{Repository, by_repository};
pub use saves::{Wanted, place_of};
pub use size::Folder;
pub use thing::{Lasting, list_price, traffic_price};

/// The time between two questions to a provider that has not finished yet, and how many are asked.
const PAUSE: SignedDuration = SignedDuration::from_secs(10);
const TRIES: u32 = 30;

/// What every step needs: whose home and records these are, which caps hold, and which provider to ask.
pub struct Keeping<'a> {
    pub home: &'a Home,
    pub store: &'a Store,
    pub node: &'a NodeId,
    pub config: &'a Config,
    /// Where a cap's month begins.
    pub zone: &'a TimeZone,
    pub clock: &'a dyn Clock,
    pub provider: &'a dyn Provider,
}

impl Keeping<'_> {
    /// Held through one thing's making, deleting or recovery.
    fn lock(&self, id: &RecordId) -> Result<Lock, Refusal> {
        Lock::take_or_refuse(&self.home.lock(id.as_str()), "changing this")
    }

    /// Changes the record as the database holds it now, and gives it back like that. What the caller read before may
    /// be old, and written back whole it would undo what another program has changed since.
    fn keep(&self, record: &mut Record, change: impl FnOnce(&mut Kept)) -> Result<(), Refusal> {
        *record = self.store.write(|write| {
            let mut now = fresh(write, &record.id)?;
            change(kept_mut(&mut now)?);
            now.changed_at = self.clock.now();
            write.put(&now)?;
            Ok(now)
        })?;
        Ok(())
    }

    /// The record as it stands in the database. Its state changes only under its lock.
    fn read(&self, id: &RecordId) -> Result<Option<Row>, Refusal> {
        self.store.get(id)
    }

    /// What is left of each cap that covers it, once what it costs ahead is set aside.
    fn room(&self, records: &Records, record: &Record) -> Result<Vec<Room>, Refusal> {
        let ahead = anyrig_caps::ahead_of(kept_of(record)?, self.clock.now(), self.zone)?;
        self.room_for(records, record, ahead)
    }

    /// The same for a thing that is among the records already and will cost more, such as a bucket that grows. Only
    /// the difference is new. What it has cost until now is in the records. `spends` is what it costs at this moment and
    /// never again, such as the traffic of a copy.
    fn room_for_more(
        &self,
        records: &Records,
        before: &Kept,
        after: &Record,
        spends: Usd,
    ) -> Result<(), Refusal> {
        let now = self.clock.now();
        let was = anyrig_caps::ahead_of(before, now, self.zone)?;
        let is = anyrig_caps::ahead_of(kept_of(after)?, now, self.zone)?;
        // What it spends at once counts in both.
        let with = |more: Usd| more.checked_add(spends).unwrap_or(more);
        let more = Ahead {
            day: with(is.day.less(was.day)),
            month: with(is.month.less(was.month)),
        };
        // A date that comes nearer always has room, also when a cap is full.
        if more == Ahead::default() {
            return Ok(());
        }
        self.room_for(records, after, more).map(drop)
    }

    fn room_for(
        &self,
        records: &Records,
        record: &Record,
        ahead: Ahead,
    ) -> Result<Vec<Room>, Refusal> {
        self.with_book(records, |book| book.check_kept(record, ahead))
    }

    /// Asks the caps, with everything that could hide a cost.
    fn with_book<T>(
        &self,
        records: &Records,
        ask: impl FnOnce(&Book<'_>) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        let now = self.clock.now();
        let mut unknown = Vec::new();
        for id in self.home.proofs()? {
            // A start writes its record before its proof, and may have done so after the list was read.
            if !records.know(&id) && self.store.get(&id)?.is_none() {
                unknown.push(id);
            }
        }
        let lost_kept = anyrig_lifecycle::lost_kept(self.home, self.store, records)?;
        let book = Book::open(records, &unknown, self.config, now, self.zone)?;
        ask(&book.and_lost_kept(&lost_kept))
    }

    /// Refuses when the login now opens another account than the one the thing lies in. Every answer from there
    /// would be about somebody else's things.
    async fn same_account(&self, account_id: &str) -> Result<(), Refusal> {
        let now = self.provider.account_id().await?;
        if now == account_id {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::NotOurs,
            format!("The login opens account {now} now, and this lies in account {account_id}"),
            "Point the profile back at that account, then try again",
        ))
    }

    /// Whether the open provider, with its login, is the one that made it.
    fn is_ours(&self, provider: &str, profile: &str) -> bool {
        let own = self.provider.profile();
        provider == self.provider.name() && own.is_none_or(|own| own == profile)
    }
}

/// The record as this change sees it. Nobody can change it before the change is done.
fn fresh(write: &Change<'_>, id: &RecordId) -> Result<Record, Refusal> {
    match write.get(id)? {
        Some(Row::Sound(record)) => Ok(*record),
        _ => Err(not_kept(id)),
    }
}

fn kept_of(record: &Record) -> Result<&Kept, Refusal> {
    record.kept().ok_or_else(|| not_kept(&record.id))
}

fn kept_mut(record: &mut Record) -> Result<&mut Kept, Refusal> {
    let id = record.id.clone();
    match &mut record.body {
        Body::Kept(kept) => Ok(kept),
        _ => Err(not_kept(&id)),
    }
}

/// A disk of so many GiB holds these bytes.
fn whole_gib(bytes: u64) -> u32 {
    u32::try_from(bytes.div_ceil(GIB)).unwrap_or(u32::MAX)
}

fn not_kept(id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::NotFound,
        format!("Record {id} is no bucket, snapshot or image"),
        "See what is kept: anyrig bucket ls, anyrig snapshot ls, anyrig image ls",
    )
}

fn another_computers(id: &RecordId, owner: &str) -> Refusal {
    Refusal::new(
        Cause::NotOurs,
        format!("{id} belongs to another computer, {owner}"),
        "Do it on that computer",
    )
}

/// The refusal for a provider that keeps nothing of this kind.
fn keeps_none(provider: &str, what: What) -> Refusal {
    Refusal::new(
        Cause::Unsupported,
        format!("{provider} keeps no {} with anyrig", what.word()),
        "Name an account of another provider",
    )
}
