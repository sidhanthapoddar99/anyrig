//! Giving a running server more time.

use anyrig_base::steps;
use anyrig_caps::{Room, cost_of};
use anyrig_store::{Records, Row, Shared};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    server::ServerState,
};
use jiff::Timestamp;

use crate::{
    Lifecycle, end::another_computers, not_a_server, own_end::Made, reservation_mut,
    reservation_of, server_mut,
};

/// A server with a later end, and what that takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Longer {
    pub record: Record,
    /// The end it had proved before.
    pub old_end: Timestamp,
    /// The most it can cost until the later end, and how much more of the caps that is.
    pub most: Usd,
    pub adds: Usd,
    /// What is left of each cap that covers it.
    pub rooms: Vec<Room>,
}

impl Lifecycle<'_> {
    /// Says what a later end would take, and refuses what [`Lifecycle::extend`] would refuse without asking
    /// the provider. It writes nothing.
    pub fn quote_extension(&self, id: &RecordId, end: Timestamp) -> Result<Longer, Refusal> {
        let (record, _) = self.in_use(id, end)?;
        let proofs = self.home.proofs()?;
        let shared = self.store.shared_by(&record)?;
        let records = self.store.list(false)?;
        self.longer(record, end, proofs, &records, shared.as_ref())
    }

    /// Gives a running server a later end. The money for the longer time is reserved first, and the record's
    /// proved end changes only when the server was read back to hold the new one. A server of a fleet or a pool
    /// stays under the limit that it was started under, whoever asks.
    pub async fn extend(&self, id: &RecordId, end: Timestamp) -> Result<Longer, Refusal> {
        let _lock = self.lock(id.as_str())?;
        let (record, provider_id) = self.in_use(id, end)?;
        self.same_account(&record.account.account_id).await?;
        self.still_ours(&record).await?;
        let mut longer = self.reserve_until(record, end)?;
        steps::reached("extend.reserved");
        // Even a lost answer is settled by reading the end back.
        let server = server_mut(&mut longer.record)?;
        let parts = server.parts.clone();
        let made = Made {
            id,
            provider_id: &provider_id,
            parts: &parts,
        };
        let moved = self.move_end(made, end).await;
        steps::reached("extend.moved");
        let proved = self.settled_end(made).await?;
        // A provider may round the end down. Later than the money reaches is never accepted.
        let old_end = longer.old_end;
        let is_later = |proved: &Timestamp| *proved <= end && *proved > old_end;
        let Some(proved) = proved.filter(is_later) else {
            let why = moved.err().map_or_else(
                || "it did not take the new end".to_owned(),
                |failure| failure.message,
            );
            return Err(Refusal::new(
                Cause::EndNotProved,
                format!("Server {id} was not extended: {why}"),
                "It still ends at its old time. Try again",
            ));
        };
        self.keep(&mut longer.record, |server| {
            server.proved_end = Some(proved);
        })?;
        steps::reached("extend.proved");
        Ok(longer)
    }

    /// The record of a server that is in use here and can get this later end, and the provider's ID of it.
    fn in_use(&self, id: &RecordId, end: Timestamp) -> Result<(Record, String), Refusal> {
        let record = match self.store.get(id)? {
            Some(Row::Sound(record)) if record.owner == *self.node => *record,
            Some(Row::Sound(record)) => return Err(another_computers(id, record.owner.as_str())),
            Some(Row::Damaged(damaged)) => {
                return Err(Refusal::new(
                    Cause::RecordDamaged,
                    format!("Record {id} cannot be read: {}", damaged.why),
                    format!("End the server instead: anyrig down {id}"),
                ));
            }
            None => {
                return Err(Refusal::new(
                    Cause::NotFound,
                    format!("There is no server {id}"),
                    "Look at the list of servers: anyrig ps",
                ));
            }
        };
        let server = record.server().ok_or_else(|| not_a_server(id))?;
        let (Some(provider_id), ServerState::Proved, Some(proved)) =
            (&server.provider_id, server.state, server.proved_end)
        else {
            return Err(Refusal::new(
                Cause::NotFound,
                format!("Server {id} is not in use"),
                "Start another one",
            ));
        };
        if !self.provider.abilities().end_moves {
            return Err(Refusal::new(
                Cause::Unsupported,
                format!("{} cannot move a server's end", self.provider.name()),
                "Start another server for the rest of the work",
            ));
        }
        if end <= proved {
            return Err(Refusal::new(
                Cause::Usage,
                "It already runs that long",
                "Give a later end",
            ));
        }
        let provider_id = provider_id.clone();
        Ok((record, provider_id))
    }

    /// Refuses unless the proof of this record names a server that runs now.
    async fn still_ours(&self, record: &Record) -> Result<(), Refusal> {
        let (id, server) = (&record.id, record.server());
        let Some(proof) = self.proof_of(record)? else {
            let region = server.map(|server| server.region.as_str());
            let provider_id = server.and_then(|server| server.provider_id.as_deref());
            return Err(self.no_proof(id, &record.account, region, provider_id));
        };
        let runs = match &proof.made {
            Some(made) => self.still_runs(&proof, made).await?,
            None => false,
        };
        if runs {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::NotFound,
            format!("Server {id} no longer runs"),
            "Start another one",
        ))
    }

    /// Raises the reservation to the later end, in one change with the server's record. Only what that adds
    /// has to fit under the caps. When it does not, nothing is written.
    fn reserve_until(&self, record: Record, end: Timestamp) -> Result<Longer, Refusal> {
        self.store.write(|write| {
            let records = write.list(false)?;
            let shared = write.shared_by(&record)?;
            let proofs = self.home.proofs()?;
            let longer = self.longer(record, end, proofs, &records, shared.as_ref())?;
            let id = &longer.record.id;
            let mut reservation =
                reservation_of(records.sound, id).ok_or_else(|| not_a_server(id))?;
            if let Some(body) = reservation_mut(&mut reservation) {
                body.amount = body.amount.max(longer.most);
            }
            reservation.changed_at = longer.record.changed_at;
            write.put(&reservation)?;
            write.put(&longer.record)?;
            Ok(longer)
        })
    }

    /// The record with the later end that money is set aside for, and what that takes of the caps.
    fn longer(
        &self,
        mut record: Record,
        end: Timestamp,
        proofs: Vec<RecordId>,
        records: &Records,
        shared: Option<&Shared>,
    ) -> Result<Longer, Refusal> {
        let now = self.clock.now();
        let server = server_mut(&mut record)?;
        let old_end = server.proved_end.unwrap_or(server.reserved_end);
        server.reserved_end = server.reserved_end.max(end);
        let from = server.started_at.unwrap_or(now);
        let most = cost_of(server.price_per_hour, from, server.reserved_end)?;
        record.changed_at = now;
        let mut adds = Usd::ZERO;
        let rooms = self.room(proofs, records, &record, |book| {
            let money = book.server(&record.id);
            adds = money.ok_or_else(|| not_a_server(&record.id))?.adds(most);
            shared.map_or(Ok(()), |shared| book.check_shared(shared, adds))?;
            Ok(adds)
        })?;
        Ok(Longer {
            record,
            old_end,
            most,
            adds,
            rooms,
        })
    }
}
