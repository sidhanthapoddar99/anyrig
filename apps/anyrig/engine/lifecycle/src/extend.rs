//! Giving a running server more time.

use anyrig_base::steps;
use anyrig_caps::{Room, cost_with};
use anyrig_provider_contract::OwnEnd;
use anyrig_store::{Records, Row, Shared};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    server::ServerState,
};
use jiff::{SignedDuration, Timestamp};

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
    /// What the saves of its jobs can cost more in that time. It is in both.
    pub adds_saves: Usd,
    /// What is left of each cap that covers it.
    pub rooms: Vec<Room>,
}

impl Lifecycle<'_> {
    /// Says what a later end would take, and refuses what [`Lifecycle::extend`] would refuse without asking
    /// the provider. It writes nothing.
    pub fn quote_extension(&self, id: &RecordId, end: Timestamp) -> Result<Longer, Refusal> {
        let (record, _, end) = self.in_use(id, end)?;
        let proofs = self.home.proofs()?;
        let shared = self.store.shared_by(&record)?;
        let records = self.store.list(false)?;
        self.longer(record, end, proofs, &records, shared.as_ref())
    }

    /// Gives a running server a later end. The money for the longer time is reserved first, and the record's
    /// proved end changes only when the server was read back to hold the new one. A server of a fleet or a pool
    /// stays under the limit that it was started under, whoever asks.
    pub async fn extend(&self, id: &RecordId, end: Timestamp) -> Result<Longer, Refusal> {
        let _lock = self.lock(id.as_str()).await?;
        let (record, provider_id, end) = self.in_use(id, end)?;
        self.same_account(&record.account.account_id).await?;
        self.still_ours(&record).await?;
        let server = record.server().ok_or_else(|| not_a_server(id))?;
        let (parts, price) = (server.parts.clone(), server.price_per_hour);
        let made = Made {
            id,
            provider_id: &provider_id,
            parts: &parts,
            price,
        };
        // Before any money is set aside, because a server that cannot last so long keeps its old end.
        self.lasts_until(made, end).await?;
        let mut longer = self.reserve_until(record, end)?;
        let old_end = longer.old_end;
        steps::reached("extend.reserved");
        // Even a lost answer is settled by reading the end back.
        let moved = self.move_end(made, end).await;
        steps::reached("extend.moved");
        let proved = self.settled_end(made).await;
        if self.is_linked() && !matches!(&proved, Ok(Some(now)) if *now > old_end && *now <= end) {
            let why = moved.and(proved.map(drop)).err();
            return Err(self.move_back(&mut longer.record, made, old_end, why).await);
        }
        // A provider may round the end down. Later than the money reaches is never accepted.
        let is_later = |proved: &Timestamp| *proved <= end && *proved > old_end;
        let Some(proved) = proved?.filter(is_later) else {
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

    /// A later end was not proved, so the old one is written back and read again. Until a read proves it, the machine
    /// may go by either, and the later of the two stays in the record and in every cap.
    async fn move_back(
        &self,
        record: &mut Record,
        made: Made<'_>,
        old_end: Timestamp,
        why: Option<Refusal>,
    ) -> Refusal {
        let id = made.id;
        let why = why.map_or_else(
            || "it did not take the new end".to_owned(),
            |why| why.message,
        );
        // Even a lost answer is settled by reading the end back.
        let _ = self.move_end(made, old_end).await;
        steps::reached("extend.moved-back");
        let is_back = match self.settled_end(made).await {
            // Whole seconds, and never later than it was.
            Ok(Some(now)) if now <= old_end => self.settle_reservation(record, now),
            Ok(_) => Err(not_a_server(id)),
            Err(why) => Err(why),
        };
        let (message, fix) = if is_back.is_ok() {
            (
                format!("Server {id} was not extended: {why}"),
                "It still ends at its old time. Try again".to_owned(),
            )
        } else {
            (
                format!(
                    "Server {id} was not extended, and it does not say which end it goes by now: {why}"
                ),
                format!(
                    "It ends at its old time or at the new one, and the caps count the later one until it says \
                     so. The next command that starts something looks again. To be sure: anyrig down {id}"
                ),
            )
        };
        Refusal::new(Cause::EndNotProved, message, fix)
    }

    /// Writes down the end that the server has just proved, and gives back what was set aside beyond it.
    pub(crate) fn settle_reservation(
        &self,
        record: &mut Record,
        end: Timestamp,
    ) -> Result<(), Refusal> {
        let (now, asked_at) = (self.clock.now(), record.created_at);
        let server = server_mut(record)?;
        let beyond = server.beside.copied_beyond();
        let amount = cost_with(server, asked_at, end)?.less(beyond);
        server.reserved_end = end;
        server.proved_end = Some(end);
        record.changed_at = now;
        self.store.write(|write| {
            let its = reservation_of(write.list(true)?.sound, &record.id);
            if let Some(mut reservation) = its {
                if let Some(body) = reservation_mut(&mut reservation) {
                    body.amount = body.amount.min(amount);
                }
                reservation.changed_at = now;
                write.put(&reservation)?;
            }
            write.put(record)
        })
    }

    /// The record of a server that is in use here and can get a later end, the provider's ID of it, and that end as
    /// the provider keeps it.
    fn in_use(
        &self,
        id: &RecordId,
        asked: Timestamp,
    ) -> Result<(Record, String, Timestamp), Refusal> {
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
        let end = self.later_end(proved, asked)?;
        let provider_id = provider_id.clone();
        Ok((record, provider_id, end))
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
        if self.provider.abilities().own_end == OwnEnd::ByCallFromInside
            && let Some(made) = &proof.made
        {
            return Err(self.not_running(id, &made.id));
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
        let had = record.server().map(|server| server.reserved_end);
        self.store.write(|write| {
            let records = write.list(false)?;
            let shared = write.shared_by(&record)?;
            let proofs = self.home.proofs()?;
            let longer = self.longer(record, end, proofs, &records, shared.as_ref())?;
            let id = &longer.record.id;
            let more = had.map(|had| end.duration_since(had)).unwrap_or_default();
            if more > SignedDuration::ZERO {
                write.saves_go_on(id, more)?;
            }
            let mut reservation =
                reservation_of(records.sound, id).ok_or_else(|| not_a_server(id))?;
            if let Some(body) = reservation_mut(&mut reservation) {
                // What its copies cost beyond the first reservation is counted beside it.
                let beyond = longer.record.server().map(|its| its.beside.copied_beyond());
                let most = longer.most.less(beyond.unwrap_or_default());
                body.amount = body.amount.max(most);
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
        let more = end.duration_since(server.reserved_end);
        let mut adds_saves = Usd::ZERO;
        if more > SignedDuration::ZERO {
            // No cap could hold back what goes out of a server that runs already, so it is asked for here.
            adds_saves = server.beside.saves.grows_by(more);
            let saves = &mut server.beside.saves;
            let most = saves.most.checked_add(adds_saves);
            saves.most = most.unwrap_or(Usd::from_micros(u64::MAX));
            server.reserved_end = end;
        }
        let from = server.started_at.unwrap_or(now);
        self.check_longest(from, end)?;
        let most = cost_with(server, from, server.reserved_end)?;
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
            adds_saves,
            rooms,
        })
    }
}
