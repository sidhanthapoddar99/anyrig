//! Ending a server.

use anyrig_base::steps;
use anyrig_caps::cost_of;
use anyrig_store::{Damaged, Row};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    server::ServerState,
};
use jiff::Timestamp;

use crate::{Lifecycle, PAUSE, TRIES, not_a_server, reservation_mut, reservation_of, server_mut};

impl Lifecycle<'_> {
    /// Ends a server and returns once the provider says that it is gone. A server that is already gone
    /// counts as ended. It reads only this server's record, so another damaged record never stops it.
    pub async fn end(&self, id: &RecordId) -> Result<(), Refusal> {
        let _lock = self.lock(id.as_str())?;
        match self.store.get(id)? {
            None => Err(Refusal::new(
                Cause::NotFound,
                format!("There is no server {id}"),
                "Look at the list of servers",
            )),
            Some(Row::Damaged(damaged)) => self.end_damaged(id, &damaged).await,
            Some(Row::Sound(record)) => {
                let mut record = *record;
                if record.owner != *self.node {
                    return Err(another_computers(id, record.owner.as_str()));
                }
                match server_mut(&mut record)?.state {
                    ServerState::Gone => Ok(()),
                    _ => self.finish(&mut record).await,
                }
            }
        }
    }

    /// Ends the server of a record this program holds the lock of.
    pub(crate) async fn finish(&self, record: &mut Record) -> Result<(), Refusal> {
        self.same_account(&record.account.account_id).await?;
        let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
        let Some(provider_id) = server.provider_id.clone() else {
            return self.finish_unseen(record).await;
        };
        let parts = server.parts.clone();
        let still_runs = self.prove_ours(&provider_id, &record.id).await?.is_some();
        self.keep(record, |server| server.state = ServerState::Ending)?;
        steps::reached("end.recorded");
        self.end_and_wait(&provider_id, &parts).await?;
        steps::reached("end.gone");
        let gone_at = if still_runs {
            self.clock.now()
        } else {
            self.latest_end(record)?
        };
        self.close(record, gone_at, None)
    }

    /// A server that was asked for and never seen: it is looked for by its tag, and ended when found.
    async fn finish_unseen(&self, record: &mut Record) -> Result<(), Refusal> {
        let found = self.provider.find(&record.id).await?;
        match found.as_slice() {
            [machine] if machine.pending => {
                self.adopt(record, machine)?;
                Box::pin(self.finish(record)).await
            }
            // It may still show up, but never past the end it was asked for with.
            [] if self.clock.now() > server_mut(record)?.reserved_end => {
                let (spent, gone_at) = (self.reserved(record)?, self.latest_end(record)?);
                self.close(record, gone_at, spent)
            }
            [] => Err(Refusal::new(
                Cause::CannotTell,
                format!(
                    "The provider does not show server {} yet, and it may still start",
                    record.id
                ),
                "Its money stays reserved until its end. Try again in a few minutes",
            )),
            _ => Err(not_certain(&record.id)),
        }
    }

    /// Ends the server of a record that cannot be read, from what is left of it: its account, the
    /// provider's own ID and its tag.
    async fn end_damaged(&self, id: &RecordId, damaged: &Damaged) -> Result<(), Refusal> {
        if damaged.owner != self.node.as_str() {
            return Err(another_computers(id, &damaged.owner));
        }
        self.same_account(&damaged.account.account_id).await?;
        let machine = match &damaged.provider_id {
            Some(provider_id) => self.prove_ours(provider_id, id).await?,
            None => match self.provider.find(id).await?.as_slice() {
                [] => None,
                [machine] if machine.pending => Some(machine.clone()),
                _ => return Err(not_certain(id)),
            },
        };
        if let Some(machine) = machine {
            self.end_and_wait(&machine.id, &machine.parts).await?;
        }
        self.store
            .write(|write| write.close_damaged(id, self.clock.now()))
    }

    /// Checks that the server with this ID carries this record's tag. `None` when it is gone already.
    async fn prove_ours(
        &self,
        provider_id: &str,
        id: &RecordId,
    ) -> Result<Option<anyrig_provider_contract::Machine>, Refusal> {
        let machine = self.provider.look(provider_id).await?;
        if machine
            .as_ref()
            .is_some_and(|machine| machine.tag.as_ref() != Some(id))
        {
            return Err(not_certain(id));
        }
        Ok(machine)
    }

    async fn end_and_wait(&self, provider_id: &str, parts: &[String]) -> Result<(), Refusal> {
        for attempt in 0..TRIES {
            // Asked again each time: a lost answer and a deletion that hangs look the same from here.
            let asked = self.provider.end(provider_id, parts).await;
            if attempt == 0 {
                steps::reached("end.asked");
            }
            match asked {
                Err(failure) if !failure.may_have_happened() => return Err(failure.into()),
                _ => {}
            }
            if self.provider.is_gone(provider_id, parts).await? {
                return Ok(());
            }
            self.clock.sleep(PAUSE).await;
        }
        Err(Refusal::new(
            Cause::CannotTell,
            format!(
                "The provider has not finished ending {provider_id}, so it may still cost money"
            ),
            "Try again in a few minutes",
        ))
    }

    fn reserved(&self, record: &Record) -> Result<Option<Usd>, Refusal> {
        let mut reservation = reservation_of(self.store.list(true)?.sound, &record.id);
        Ok(reservation
            .as_mut()
            .and_then(reservation_mut)
            .map(|reservation| reservation.amount))
    }

    /// The latest moment a server that ended by itself can have run to. Its reserved end and not its proved
    /// one, because a program that died in the middle of an extend may have moved the end already.
    /// Where something bills on after that end, it is the moment that was gone, so the cost written down is
    /// too high rather than too low.
    pub(crate) fn latest_end(&self, record: &mut Record) -> Result<Timestamp, Refusal> {
        if self.provider.abilities().bills_after_own_end {
            return Ok(self.clock.now());
        }
        Ok(server_mut(record)?.reserved_end.min(self.clock.now()))
    }

    /// Closes the record and gives back what was reserved and not spent, as one change. `spent` is worked
    /// out from the server's time when it is not given.
    pub(crate) fn close(
        &self,
        record: &mut Record,
        gone_at: Timestamp,
        spent: Option<Usd>,
    ) -> Result<(), Refusal> {
        let now = self.clock.now();
        let server = server_mut(record)?;
        let spent = match (spent, server.started_at) {
            (Some(spent), _) => spent,
            (None, Some(started_at)) => cost_of(server.price_per_hour, started_at, gone_at)?,
            (None, None) => Usd::ZERO,
        };
        server.state = ServerState::Gone;
        server.gone_at = Some(gone_at);
        record.changed_at = now;
        self.store.write(|write| {
            write.put(record)?;
            let Some(mut reservation) = reservation_of(write.list(true)?.sound, &record.id) else {
                return Ok(());
            };
            if let Some(body) = reservation_mut(&mut reservation) {
                body.spent = Some(spent);
            }
            reservation.changed_at = now;
            write.put(&reservation)
        })
    }
}

fn not_certain(id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::NotOurs,
        format!("anyrig cannot prove which server is {id}: another one carries its tag"),
        "Look at the provider's own console, and end the right one there",
    )
}

pub(crate) fn another_computers(id: &RecordId, owner: &str) -> Refusal {
    Refusal::new(
        Cause::NotOurs,
        format!("Server {id} belongs to another computer, {owner}"),
        "Do it on that computer",
    )
}
