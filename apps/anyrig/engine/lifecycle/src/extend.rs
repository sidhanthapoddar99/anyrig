//! Giving a running server more time.

use anyrig_base::steps;
use anyrig_caps::cost_of;
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::ServerState,
};
use jiff::Timestamp;

use crate::{
    Lifecycle, end::another_computers, not_a_server, reservation_mut, reservation_of, server_mut,
};

impl Lifecycle<'_> {
    /// Moves a server's own end to `end`. The money for the longer time is reserved first. The record's
    /// proved end changes only when the server was read back to hold the new one.
    pub async fn extend(&self, id: &RecordId, end: Timestamp) -> Result<Record, Refusal> {
        let _lock = self.lock(id.as_str())?;
        let mut record = match self.store.get(id)? {
            Some(Row::Sound(record)) if record.owner == *self.node => *record,
            Some(Row::Sound(record)) => return Err(another_computers(id, record.owner.as_str())),
            Some(Row::Damaged(damaged)) => {
                return Err(Refusal::new(
                    Cause::RecordDamaged,
                    format!("Record {id} cannot be read: {}", damaged.why),
                    "End the server instead",
                ));
            }
            None => {
                return Err(Refusal::new(
                    Cause::NotFound,
                    format!("There is no server {id}"),
                    "Look at the list of servers",
                ));
            }
        };
        let server = server_mut(&mut record)?;
        let provider_id = match (&server.provider_id, server.state) {
            (Some(provider_id), ServerState::Proved) => provider_id.clone(),
            _ => {
                return Err(Refusal::new(
                    Cause::NotFound,
                    format!("Server {id} is not in use"),
                    "Start another one",
                ));
            }
        };
        if !self.provider.abilities().end_moves {
            return Err(Refusal::new(
                Cause::Unsupported,
                format!("{} cannot move a server's end", self.provider.name()),
                "Start another server for the rest of the work",
            ));
        }
        let old = server.proved_end;
        if old.is_some_and(|proved| end <= proved) {
            return Err(Refusal::new(
                Cause::Usage,
                "It already runs that long",
                "Give a later end",
            ));
        }
        self.same_account(&record.account.account_id).await?;
        self.still_ours(&record).await?;
        self.reserve_until(&mut record, end)?;
        steps::reached("extend.reserved");
        // Even a lost answer is settled by reading the end back.
        let moved = self.provider.move_end(&provider_id, end).await;
        steps::reached("extend.moved");
        let proved = self.provider.prove_end(&provider_id).await?;
        // A provider may round the end down. Later than the money reaches is never accepted.
        let Some(proved) = proved.filter(|proved| *proved <= end && Some(*proved) > old) else {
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
        self.keep(&mut record, |server| server.proved_end = Some(proved))?;
        steps::reached("extend.proved");
        Ok(record)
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
    fn reserve_until(&self, record: &mut Record, end: Timestamp) -> Result<(), Refusal> {
        let now = self.clock.now();
        let server = server_mut(record)?;
        server.reserved_end = server.reserved_end.max(end);
        let amount = cost_of(
            server.price_per_hour,
            server.started_at.unwrap_or(now),
            server.reserved_end,
        )?;
        record.changed_at = now;
        self.store.write(|write| {
            let records = write.list(false)?;
            let book = self.book(&records)?;
            book.check_end(end)?;
            let money = book
                .server(&record.id)
                .ok_or_else(|| not_a_server(&record.id))?;
            book.check(&record.account, money.adds(amount))?;
            let mut reservation = reservation_of(records.sound, &record.id)
                .ok_or_else(|| not_a_server(&record.id))?;
            if let Some(body) = reservation_mut(&mut reservation) {
                body.amount = body.amount.max(amount);
            }
            reservation.changed_at = now;
            write.put(&reservation)?;
            write.put(record)
        })
    }
}
