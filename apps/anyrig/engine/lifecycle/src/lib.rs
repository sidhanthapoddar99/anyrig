//! Starting, extending and ending a rented server, so that a crash at any step leaves nothing that no
//! record and no tag can find.
//!
//! Four rules hold everywhere here:
//! - A record is written before the provider is asked, and it closes only when the provider says that
//!   this exact server is gone.
//! - Every step runs under the server's own lock. The system frees it when its holder dies, so a free
//!   lock proves that a start is no longer at work.
//! - "I could not find out" is an error, never "it is gone".
//! - Only a server that a proof on this computer names is ever ended or changed.
//! - A start gives back only a server on which ssh works, with the host key it was given, and which has proved
//!   that it ends by itself. Any other one is ended again. Where a provider has no ssh, its own connection and
//!   the mark of the record take the place of both, see `linked.rs`.
//!
//! And one about money: it is set aside before the provider is asked, in the same change of the database
//! that found room for it under every cap. Ending a server never asks for a cap.

mod any;
mod end;
mod ends;
mod extend;
mod group;
mod hand_over;
mod job;
mod key;
mod limits;
mod linked;
mod offers;
mod one_look;
mod own_end;
mod proof;
mod reach;
mod recover;
mod request;
mod source;
mod start;
mod stop;
mod taken;

use std::time::Duration;

use anyrig_access::{Access, LIMITS, Limits};
use anyrig_base::{clock::Clock, home::Home, lock::Lock};
use anyrig_caps::{Book, Room};
use anyrig_config::Config;
use anyrig_provider_contract::Provider;
use anyrig_store::{Records, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    money::Usd,
    record::{Body, Record, Reservation},
    server::Server,
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

pub use any::{Both, StartedAny, is_none_left};
pub use end::Ended;
pub use extend::Longer;
pub use group::{GroupQuote, NotStarted, StartedGroup};
pub use hand_over::HandOver;
pub use job::AtWork;
pub use offers::{at_own_rates, offers, offers_with_disk};
pub use reach::Progress;
pub use recover::{Look, Outcome, Recovered, Rest};
pub use request::{Full, JobSends, Quote, Request, SHORTEST, Size};
pub use source::to_use;
pub use start::Started;
pub use stop::Stop;

/// The time between two questions to a provider that has not finished yet.
const PAUSE: SignedDuration = SignedDuration::from_secs(10);

/// How long work on a server waits for a look at it, in real time. A look asks the provider, and it ends the
/// server when nothing else would.
const A_LOOK: Duration = Duration::from_mins(1);

/// How long a repeated request should wait for the first one, which may still be at its start. Longer than
/// a start takes that has to look for its server and to wait until ssh works on it.
pub const PATIENCE: Duration = Duration::from_mins(10);
// A container may take half as long again as a machine.
const _: () = assert!(PATIENCE.as_secs() * 2 > LIMITS.boot.as_secs().unsigned_abs() * 3);

/// What every step needs: whose home and records these are, which caps hold, and which provider to ask.
pub struct Lifecycle<'a> {
    pub home: &'a Home,
    pub store: &'a Store,
    pub node: &'a NodeId,
    /// The accounts and the caps, as the file says now.
    pub config: &'a Config,
    /// Where a cap's month begins.
    pub zone: &'a TimeZone,
    pub clock: &'a dyn Clock,
    pub provider: &'a dyn Provider,
    /// How long a request waits for the first one with the same key, in real time.
    pub patience: Duration,
    /// How long ssh may take.
    pub limits: Limits,
    /// Hears how far a start is, because it can take minutes.
    pub progress: &'a (dyn Fn(Progress) + Sync),
}

impl Lifecycle<'_> {
    /// Held through one server's start, extend or end. Recovery holds it too, and a service runs that again
    /// and again, so whoever has work to do waits for it and never for other work.
    async fn lock(&self, id: &str) -> Result<Lock, Refusal> {
        let lock = Lock::after_a_look(&self.home.lock(id), A_LOOK).await?;
        lock.ok_or_else(|| {
            Refusal::new(
                Cause::Busy,
                "Another anyrig is changing this server",
                "Wait for it to finish, then try again",
            )
        })
    }

    fn access(&self, id: &RecordId) -> Access {
        Access::new(self.home, id, self.limits)
    }

    /// Writes the server's record as it stands now.
    fn keep(&self, record: &mut Record, change: impl FnOnce(&mut Server)) -> Result<(), Refusal> {
        change(server_mut(record)?);
        record.changed_at = self.clock.now();
        self.store.write(|write| write.put(record))
    }

    /// What is left of each cap that covers this server's account, once `adds` says how much more of them it
    /// takes. Refuses when it passes one, or when its end is too late. The proofs have to be read before the
    /// records, or inside the same change: a start writes its record first, so none of them then looks lost.
    fn room(
        &self,
        proofs: Vec<RecordId>,
        records: &Records,
        record: &Record,
        adds: impl FnOnce(&Book<'_>) -> Result<Usd, Refusal>,
    ) -> Result<Vec<Room>, Refusal> {
        let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
        let mut lost = proofs;
        lost.retain(|id| !records.know(id));
        let lost_kept = lost_kept(self.home, self.store, records)?;
        let book = Book::open(records, &lost, self.config, self.clock.now(), self.zone)?;
        let book = book.and_lost_kept(&lost_kept);
        book.check_end(record, server.reserved_end)?;
        let adds = adds(&book)?;
        book.check(record, adds)
    }

    /// Refuses when the login now opens another account than the one the server lives in. Every answer
    /// from there would be about somebody else's servers.
    async fn same_account(&self, account_id: &str) -> Result<(), Refusal> {
        let now = self.provider.account_id().await?;
        if now == account_id {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::NotOurs,
            format!(
                "The login opens account {now} now, and this server is in account {account_id}"
            ),
            "Point the profile back at that account, then try again",
        ))
    }
}

/// The buckets, snapshots and images that have a proof here and no record, as after the database was lost. Each one
/// is looked up again, because a making writes its record first, and it may have done so after the list was read.
pub fn lost_kept(home: &Home, store: &Store, records: &Records) -> Result<Vec<RecordId>, Refusal> {
    let mut lost = Vec::new();
    for id in home.kept_proofs()? {
        if !records.know(&id) && store.get(&id)?.is_none() {
            lost.push(id);
        }
    }
    Ok(lost)
}

/// When the server of this record was asked for. The ID says so even when nothing else can be read any more.
fn asked_at(id: &RecordId) -> Timestamp {
    let millis = i64::try_from(id.millis()).unwrap_or(i64::MAX);
    Timestamp::from_millisecond(millis).unwrap_or(Timestamp::MAX)
}

fn server_mut(record: &mut Record) -> Result<&mut Server, Refusal> {
    let id = record.id.clone();
    match &mut record.body {
        Body::Server(server) => Ok(server),
        _ => Err(not_a_server(&id)),
    }
}

fn not_a_server(id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::NotFound,
        format!("Record {id} is no server"),
        "Give the ID of a server",
    )
}

/// What is set aside for this server, among these records.
fn reservation_of(records: Vec<Record>, server: &RecordId) -> Option<Record> {
    records
        .into_iter()
        .find(|record| matches!(&record.body, Body::Reservation(its) if its.server == *server && its.spent.is_none()))
}

fn reservation_mut(record: &mut Record) -> Option<&mut Reservation> {
    match &mut record.body {
        Body::Reservation(reservation) => Some(reservation),
        _ => None,
    }
}
