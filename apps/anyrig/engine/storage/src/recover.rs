//! Cleaning up after a program that stopped halfway, and deleting what is past its date. It runs before anything
//! new is made or started.

use anyrig_base::{
    kept_proof::{FoundKept, KeptProof, unreadable},
    lock::Lock,
};
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{KeptState, UseFor, What},
    record::Record,
    server::LATE,
};

use crate::{Keeping, delete::Files, kept_of};

/// What was done about one open thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It stands as its record says.
    Fine,
    /// Another program is at work on it.
    Busy,
    /// Its date had passed, and it is gone.
    PastItsDate,
    /// Its making or its deleting had stopped halfway, or somebody deleted it elsewhere. It is gone.
    Gone,
    /// It never became something that can be used, for this reason, and it is deleted again.
    Refused(Refusal),
    /// It could not be settled. It is tried again on the next run.
    Unsettled(Refusal),
    /// It stands as its record says, and a person has to know this about it.
    Noted(Refusal),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovered {
    pub id: String,
    /// Nothing when nobody can read what it is.
    pub what: Option<What>,
    pub name: Option<String>,
    pub outcome: Outcome,
}

impl Keeping<'_> {
    /// Looks at everything open that this computer keeps with this provider and this login. One that cannot be
    /// settled never stops the others. With `only_due` it asks nothing about one that is ready and not past its date,
    /// because each of them costs a question, and the background service looks many times a day.
    pub async fn recover(&self, only_due: bool) -> Result<Vec<Recovered>, Refusal> {
        let records = self.store.list(true)?;
        let mut recovered = Vec::new();
        for record in records.sound {
            let Some(kept) = record.kept() else {
                continue;
            };
            let is_ours = self.is_ours(&record.account.provider, &record.account.profile);
            let is_due = kept.state != KeptState::Ready
                || (kept.goes_at_its_date() && kept.delete_on <= self.clock.now());
            if record.owner != *self.node || !is_ours || (only_due && !is_due) {
                continue;
            }
            let outcome = self.settle(&record.id).await;
            recovered.push(Recovered {
                id: record.id.to_string(),
                what: Some(kept.what),
                name: Some(record.name.clone()),
                outcome: outcome.unwrap_or_else(Outcome::Unsettled),
            });
        }
        for damaged in records.damaged.into_iter().filter(|one| one.is_kept()) {
            let refusal = Refusal::new(
                Cause::RecordDamaged,
                format!("Record {} cannot be read: {}", damaged.id, damaged.why),
                format!(
                    "Delete what it stands for, then try again: anyrig snapshot rm {}",
                    damaged.id
                ),
            );
            recovered.push(Recovered {
                id: damaged.id,
                what: None,
                name: None,
                outcome: Outcome::Unsettled(refusal),
            });
        }
        for id in self.home.kept_proofs()? {
            let settled = self.settle_proof(&id).await;
            if let Some((what, outcome)) =
                settled.unwrap_or_else(|why| Some((None, Outcome::Unsettled(why))))
            {
                recovered.push(Recovered {
                    id: id.to_string(),
                    what,
                    name: None,
                    outcome,
                });
            }
        }
        Ok(recovered)
    }

    /// A proof whose record is closed is removed. One without any record is what is left after the database was
    /// lost: what it names may be in use, so it is named and never deleted here.
    async fn settle_proof(
        &self,
        id: &RecordId,
    ) -> Result<Option<(Option<What>, Outcome)>, Refusal> {
        if self.read(id)?.is_some_and(|row| row.is_open()) {
            return Ok(None);
        }
        let Some(_lock) = Lock::try_take(&self.home.lock(id.as_str()))? else {
            return Ok(None);
        };
        match self.read(id)? {
            Some(row) if row.is_open() => return Ok(None),
            Some(_) => {
                return anyrig_base::files::remove(&self.home.kept_proof(id)).map(|()| None);
            }
            None => {}
        }
        let proof = match KeptProof::read(self.home, id)? {
            FoundKept::Whole(proof) => *proof,
            FoundKept::Unreadable => return Err(unreadable(self.home, id)),
            FoundKept::Missing => return Ok(None),
        };
        if !self.is_ours(&proof.provider, &proof.profile) {
            return Ok(None);
        }
        self.same_account(&proof.account_id).await?;
        let is_over = match &proof.made {
            Some(made) => {
                self.is_gone(proof.what, &made.id, &made.parts, made.made_at)
                    .await?
            }
            None => {
                let waited = self.clock.now().duration_since(proof.asked_at);
                waited > LATE && self.by_tag(&proof).await?.is_none()
            }
        };
        if is_over {
            anyrig_base::files::remove(&self.home.kept_proof(id))?;
            return Ok(Some((Some(proof.what), Outcome::Gone)));
        }
        Err(proof.not_recorded())
    }

    async fn settle(&self, id: &RecordId) -> Result<Outcome, Refusal> {
        let Some(_lock) = Lock::try_take(&self.home.lock(id.as_str()))? else {
            return Ok(Outcome::Busy);
        };
        // Read again under the lock: the program that held it may just have finished.
        let Some(Row::Sound(record)) = self.read(id)? else {
            return Ok(Outcome::Busy);
        };
        let mut record: Record = *record;
        let kept = kept_of(&record)?;
        if let Some(server) = &kept.of
            && matches!(kept.state, KeptState::Wanted | KeptState::Making)
        {
            // A program that was killed in the middle left the timer of that server in the place for a copy.
            self.show_left_timer(server).await?;
        }
        let files = Files::of(kept, self.clock.now());
        let settled = match kept.state {
            KeptState::Gone => Ok(Outcome::Gone),
            KeptState::Ending => self
                .finish(&mut record, files)
                .await
                .map(|()| Outcome::Gone),
            KeptState::Wanted => self.settle_wanted(&mut record).await,
            KeptState::Making | KeptState::Ready => {
                let is_making = kept.state == KeptState::Making;
                self.settle_made(&mut record, is_making).await
            }
        };
        match settled {
            Err(why) if kept_of(&record)?.state == KeptState::Gone => Ok(Outcome::Refused(why)),
            settled => settled,
        }
    }

    /// The provider may have been asked, and nobody heard the answer.
    async fn settle_wanted(&self, record: &mut Record) -> Result<Outcome, Refusal> {
        self.same_account(&record.account.account_id).await?;
        if let FoundKept::Whole(mut proof) = KeptProof::read(self.home, &record.id)? {
            let known = proof.made.clone();
            let shown = match &known {
                Some(made) => self.look(proof.what, &proof.region, &made.id).await?,
                None => self.by_tag(&proof).await?,
            };
            if let Some(shown) = shown {
                self.claim(record, &mut proof, &shown)?;
                self.settle_making(record, Some(&shown)).await?;
                return Ok(Outcome::Fine);
            }
        }
        // It closes when the provider still shows nothing long after it was asked.
        self.finish(record, Files::Stay)
            .await
            .map(|()| Outcome::Gone)
    }

    async fn settle_made(&self, record: &mut Record, is_making: bool) -> Result<Outcome, Refusal> {
        self.same_account(&record.account.account_id).await?;
        let kept = kept_of(record)?.clone();
        let mut left = Ok(Outcome::Fine);
        if kept.goes_at_its_date() && kept.delete_on <= self.clock.now() {
            match self.finish(record, Files::Ours).await {
                Ok(()) => return Ok(Outcome::PastItsDate),
                // It stays as it was, for a file of somebody else. So it goes on being looked after, and its size
                // goes on counting.
                Err(why) if kept_of(record)?.state == kept.state => left = Err(why),
                Err(why) => return Err(why),
            }
        }
        let Some(id) = kept.provider_id.clone() else {
            return Err(Refusal::internal(format!(
                "{} has no ID of its provider",
                record.id
            )));
        };
        if is_making {
            self.settle_making(record, None).await?;
        }
        let since = kept.made_at.unwrap_or(record.created_at);
        if self.is_gone(kept.what, &id, &kept.parts, since).await? {
            // Somebody deleted it in the provider's own console.
            self.finish(record, Files::Stay).await?;
            return Ok(Outcome::Gone);
        }
        if is_making {
            return left;
        }
        if kept.use_for == Some(UseFor::Saves) && left == Ok(Outcome::Fine) {
            // A rule that reaches a person's files must not stay, and somebody can write another one at any time.
            left = self
                .rule_for_saves(&id, record, kept.delete_on)
                .await
                .map(|note| note.map_or(Outcome::Fine, Outcome::Noted));
        }
        if kept.what == What::Bucket {
            self.settle_copies(&record.id, &id).await?;
        }
        if self.is_old(record)? {
            // Its cost is counted from the size, and one that cannot be read keeps the last one.
            let _ = self.read_size(record, &id).await;
        }
        left
    }
}
