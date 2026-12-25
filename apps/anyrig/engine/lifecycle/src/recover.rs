//! Cleaning up after a program that stopped halfway. It runs before anything new is started.

use anyrig_base::{
    lock::Lock,
    proof::{Found, Proof, unreadable},
};
use anyrig_store::{Records, Row};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::{LATE, ServerState},
};

use jiff::SignedDuration;

use crate::{Lifecycle, not_a_server, own_end::Made, together::Seen};

/// What was done about one open server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It runs as its record says.
    Fine,
    /// Another program is at work on it.
    Busy,
    /// Its start or its end had stopped halfway. It was ended and is gone.
    Ended,
    /// It had ended by itself, and its record is closed now.
    HadEnded,
    /// It could not be settled. It is tried again on the next run.
    Unsettled(Refusal),
    /// It is gone, and its key could not be deleted here. That is tried again on the next run.
    KeyLeft(Refusal),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovered {
    /// The record's ID as it stands in the database.
    pub id: String,
    pub outcome: Outcome,
}

/// What is left to look at once everything that has to end was settled.
#[derive(Debug)]
pub struct Rest(Records);

impl Lifecycle<'_> {
    /// Looks at every open server of this provider and this login that this computer owns. One that cannot be settled
    /// never stops the others.
    pub async fn recover(&self) -> Result<Vec<Recovered>, Refusal> {
        let (mut recovered, rest) = self.recover_ends().await?;
        recovered.extend(self.recover_rest(rest).await?);
        Ok(recovered)
    }

    /// The first part of it: every server whose end is near or over, and every start or end that stopped halfway.
    /// Nothing in here waits for the plan of calls. Whoever has several logins does this part for all of them before
    /// the other part for any.
    pub async fn recover_ends(&self) -> Result<(Vec<Recovered>, Rest), Refusal> {
        let mut records = self.store.list(true)?;
        let ours = records.sound.into_iter().filter(|record| {
            record.server().is_some()
                && record.owner == *self.node
                && self.is_ours(&record.account.provider, &record.account.profile)
        });
        let (well, ending) = ours.partition(|record| self.can_be_well(record));
        records.sound = well;
        let recovered = self.settle_all(ending, &Seen::default()).await;
        Ok((recovered, Rest(records)))
    }

    /// The other part: one look at all that should be well, and what nobody can read or no record belongs to.
    pub async fn recover_rest(&self, Rest(records): Rest) -> Result<Vec<Recovered>, Refusal> {
        let seen = self.look_at_all(&records.sound).await;
        let mut recovered = self.settle_all(records.sound, &seen).await;
        for damaged in records.damaged {
            let refusal = Refusal::new(
                Cause::RecordDamaged,
                format!("Record {} cannot be read: {}", damaged.id, damaged.why),
                format!("End its server, then try again: anyrig down {}", damaged.id),
            );
            recovered.push(Recovered {
                id: damaged.id,
                outcome: Outcome::Unsettled(refusal),
            });
        }
        for id in self.home.proofs()? {
            let outcome = match self.settle_proof(&id).await {
                Err(why) if why.cause == Cause::KeyLeft => Some(Outcome::KeyLeft(why)),
                outcome => outcome.unwrap_or_else(|why| Some(Outcome::Unsettled(why))),
            };
            if let Some(outcome) = outcome {
                let id = id.to_string();
                recovered.push(Recovered { id, outcome });
            }
        }
        Ok(recovered)
    }

    async fn settle_all(&self, records: Vec<Record>, seen: &Seen) -> Vec<Recovered> {
        let mut recovered = Vec::new();
        for record in records {
            let outcome = match self.settle(&record.id, seen).await {
                // Its proof is still there too, so it is tried again with the proofs and named there.
                Err(why) if why.cause == Cause::KeyLeft => continue,
                outcome => outcome.unwrap_or_else(Outcome::Unsettled),
            };
            recovered.push(Recovered {
                id: record.id.to_string(),
                outcome,
            });
        }
        recovered
    }

    /// Whether the open provider, with its login, is the one that this server was started with.
    fn is_ours(&self, provider: &str, profile: &str) -> bool {
        let own = self.provider.profile();
        provider == self.provider.name() && own.is_none_or(|own| own == profile)
    }

    /// A proof whose record is closed is removed, and the key with it. One that no record belongs to is what
    /// is left after the database was lost: its server may be in use, so it is named and never ended here.
    async fn settle_proof(&self, id: &RecordId) -> Result<Option<Outcome>, Refusal> {
        if self.store.get(id)?.is_some_and(|row| row.is_open()) {
            return Ok(None);
        }
        let Some(_lock) = Lock::try_take(&self.home.lock(id.as_str()))? else {
            return Ok(Some(Outcome::Busy));
        };
        match self.store.get(id)? {
            Some(row) if row.is_open() => return Ok(None),
            Some(_) => return self.forget(id).await.map(|()| None),
            None => {}
        }
        let proof = match Proof::read(self.home, id)? {
            Found::Whole(proof) => proof,
            Found::Unreadable => return Err(unreadable(self.home, id)),
            // Its server may just have been ended by its ID.
            Found::Missing => return Ok(None),
        };
        if !self.is_ours(&proof.provider, &proof.profile) {
            return Ok(None);
        }
        self.same_account(&proof.account_id).await?;
        if self.is_over(&proof).await? {
            self.forget(id).await?;
            return Ok(Some(Outcome::HadEnded));
        }
        Err(proof.not_recorded())
    }

    /// Whether the provider says that all of it is gone, or that it never came.
    async fn is_over(&self, proof: &Proof) -> Result<bool, Refusal> {
        if let Some(made) = &proof.made {
            return self.is_gone(&proof.server, &made.id, &made.parts).await;
        }
        let is_late = self.clock.now() > proof.asked_end;
        Ok(is_late
            && self
                .provider
                .find(&proof.server, &proof.region)
                .await?
                .is_empty())
    }

    async fn settle(&self, id: &RecordId, seen: &Seen) -> Result<Outcome, Refusal> {
        let Some(_lock) = Lock::try_take(&self.home.lock(id.as_str()))? else {
            return Ok(Outcome::Busy);
        };
        // Read again under the lock: the program that held it may just have finished.
        let Some(Row::Sound(record)) = self.store.get(id)? else {
            return Ok(Outcome::Busy);
        };
        let mut record: Record = *record;
        let proof = self.proof_of(&record)?;
        let machine = seen.of(&record);
        if let Some(proof) = &proof
            && machine.is_some_and(|machine| self.stands_well(&record, proof, machine))
        {
            return Ok(Outcome::Fine);
        }
        let has_proof = proof.is_some();
        let server = record.server().ok_or_else(|| not_a_server(id))?;
        match (server.state, server.provider_id.clone()) {
            (ServerState::Gone, _) => Ok(Outcome::HadEnded),
            (ServerState::Proved, Some(provider_id)) => {
                self.same_account(&record.account.account_id).await?;
                let (parts, reserved, proved) =
                    (server.parts.clone(), server.reserved_end, server.proved_end);
                if self.is_gone(id, &provider_id, &parts).await? {
                    let gone_at = self.latest_end(&mut record)?;
                    self.close(&mut record, gone_at, None).await?;
                    return Ok(Outcome::HadEnded);
                }
                if self.clock.now().duration_since(reserved) > LATE {
                    // Its own end did not work, so nothing else will ever end it.
                    return self.finish(&mut record).await.map(|_| Outcome::Ended);
                }
                if !has_proof {
                    // Said while there is time left to end it by hand.
                    let region = Some(server.region.as_str());
                    return Err(self.no_proof(id, &record.account, region, Some(&provider_id)));
                }
                // An end can sit in whole seconds, and then it is that much sooner.
                let is_moved = proved
                    .is_none_or(|end| reserved.duration_since(end) >= SignedDuration::from_secs(1));
                if is_moved {
                    // An extend stopped halfway. The server knows which end it holds.
                    let made = Made {
                        id,
                        provider_id: &provider_id,
                        parts: &parts,
                    };
                    let end = self.settled_end(made).await?;
                    let end = end.filter(|end| *end <= reserved);
                    self.keep(&mut record, |server| {
                        server.proved_end = end.or(server.proved_end)
                    })?;
                }
                Ok(Outcome::Fine)
            }
            _ => self.finish(&mut record).await.map(|_| Outcome::Ended),
        }
    }
}
