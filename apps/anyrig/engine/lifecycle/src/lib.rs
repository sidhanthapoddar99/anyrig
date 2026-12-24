//! Starting, extending and ending a rented server, so that a crash at any step leaves nothing that no
//! record and no tag can find.
//!
//! Three rules hold everywhere here:
//! - A record is written before the provider is asked, and it closes only when the provider says that
//!   this exact server is gone.
//! - Every step runs under the server's own lock. The system frees it when its holder dies, so a free
//!   lock proves that a start is no longer at work.
//! - "I could not find out" is an error, never "it is gone".

mod end;
mod extend;
mod recover;
mod start;

use anyrig_base::{clock::Clock, home::Home, lock::Lock};
use anyrig_provider_contract::Provider;
use anyrig_store::Store;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    money::Usd,
    record::{Body, Record, Reservation},
    server::Server,
};
use jiff::{SignedDuration, Timestamp};

pub use recover::{Outcome, Recovered};
pub use start::Request;

/// The time between two questions to a provider that has not finished yet, and how many are asked.
const PAUSE: SignedDuration = SignedDuration::from_secs(10);
const TRIES: u32 = 30;

/// What every step needs: whose home and records these are, and which provider to ask.
pub struct Lifecycle<'a> {
    pub home: &'a Home,
    pub store: &'a Store,
    pub node: &'a NodeId,
    pub clock: &'a dyn Clock,
    pub provider: &'a dyn Provider,
}

impl Lifecycle<'_> {
    /// Held through one server's start, extend, end or recovery.
    fn lock(&self, id: &str) -> Result<Lock, Refusal> {
        Lock::take_or_refuse(&self.home.lock(id), "changing this server")
    }

    /// Writes the server's record as it stands now.
    fn keep(&self, record: &mut Record, change: impl FnOnce(&mut Server)) -> Result<(), Refusal> {
        change(server_mut(record)?);
        record.changed_at = self.clock.now();
        self.store.write(|write| write.put(record))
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

/// The reservation of this server, among the open records.
fn reservation_of(records: Vec<Record>, server: &RecordId) -> Option<Record> {
    records
        .into_iter()
        .find(|record| matches!(&record.body, Body::Reservation(reservation) if reservation.server == *server))
}

/// The most a server can cost from `from` to `to`.
fn cost(price: Usd, from: Timestamp, to: Timestamp) -> Result<Usd, Refusal> {
    price
        .per_hour_for(to.duration_since(from))
        .ok_or_else(|| Refusal::internal("A cost is too large to count"))
}

fn reservation_mut(record: &mut Record) -> Option<&mut Reservation> {
    match &mut record.body {
        Body::Reservation(reservation) => Some(reservation),
        _ => None,
    }
}
