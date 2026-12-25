//! Deleting what is kept. Only what a proof on this computer names is deleted, by the provider's own IDs, and it
//! counts as gone only when the provider says so.

use anyrig_base::{
    files,
    kept_proof::{FoundKept, KeptProof, MadeKept, unreadable},
    steps,
};
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{Kept, KeptState, UseFor, What},
    record::Record,
    server::LATE,
    words::count,
};
use jiff::Timestamp;

use crate::{Keeping, PAUSE, TRIES, another_computers, kept_of, make::not_certain, not_kept};

/// Which files may go with a bucket. Any other one stays, and then the bucket stays too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Files {
    /// None.
    Stay,
    /// Those that a person saw and agreed to lose: nobody has changed them after this, by the provider's clock.
    Until(Timestamp),
    /// The saves, and those that this computer copied there, as they were then. For a bucket for saves whose date has
    /// passed: nobody was asked, so what somebody else put there is not anyrig's to delete.
    Ours,
}

impl Files {
    /// What a deleting that stopped halfway may go on with.
    pub(crate) fn of(kept: &Kept, now: Timestamp) -> Self {
        match kept.files_go {
            Some(moment) => Self::Until(moment),
            None if kept.use_for == Some(UseFor::Saves) && kept.delete_on <= now => Self::Ours,
            None => Self::Stay,
        }
    }
}

impl Keeping<'_> {
    /// Deletes it and returns once the provider says that it is gone. One that is gone already counts as deleted.
    /// Without a record, as after the database was lost, the proof alone is enough.
    ///
    /// `files` is how many files a person saw in the bucket. Another number is refused, because then they agreed
    /// to something else.
    pub async fn delete(&self, id: &RecordId, files: Option<u64>) -> Result<(), Refusal> {
        let _lock = self.lock(id)?;
        match self.read(id)? {
            Some(Row::Sound(record)) => {
                let mut record = *record;
                if record.owner != *self.node {
                    return Err(another_computers(id, record.owner.as_str()));
                }
                let kept = kept_of(&record)?;
                if kept.state == KeptState::Gone {
                    return files::remove(&self.home.kept_proof(id));
                }
                self.is_not_in_use(&record)?;
                let files = match kept.what {
                    What::Bucket => self.agreed_files(&record, files).await?,
                    _ => Files::Stay,
                };
                self.finish(&mut record, files).await
            }
            Some(Row::Damaged(damaged)) if damaged.is_kept() => {
                if damaged.owner != self.node.as_str() {
                    return Err(another_computers(id, &damaged.owner));
                }
                if damaged.open {
                    self.by_proof(id, files).await?;
                    let now = self.clock.now();
                    self.store.write(|write| write.close_damaged(id, now))?;
                }
                files::remove(&self.home.kept_proof(id))
            }
            Some(Row::Damaged(_)) => Err(not_kept(id)),
            None => {
                self.by_proof(id, files).await?;
                files::remove(&self.home.kept_proof(id))
            }
        }
    }

    /// Deletes the thing of a record that this program holds the lock of.
    pub(crate) async fn finish(&self, record: &mut Record, files: Files) -> Result<(), Refusal> {
        self.same_account(&record.account.account_id).await?;
        let FoundKept::Whole(mut proof) = KeptProof::read(self.home, &record.id)? else {
            return self.finish_without_proof(record).await;
        };
        self.is_same(record, &proof)?;
        let Some(made) = self.made(&mut proof).await? else {
            return self.close(record);
        };
        if files == Files::Ours && proof.what == What::Bucket {
            // Before the record says that it is being deleted, because the person has to get at that file.
            self.are_ours(&made.id, &proof).await?;
        }
        self.keep(record, |kept| {
            kept.state = KeptState::Ending;
            kept.files_go = match files {
                Files::Until(moment) => Some(moment),
                Files::Stay | Files::Ours => None,
            };
            kept.provider_id = Some(made.id.clone());
            kept.parts.clone_from(&made.parts);
            kept.made_at = Some(made.made_at);
        })?;
        steps::reached("keep.delete-recorded");
        self.delete_and_wait(&proof, &made, files).await?;
        steps::reached("keep.gone");
        let gone_at = self.clock.now();
        self.keep(record, |kept| {
            kept.state = KeptState::Gone;
            kept.gone_at = Some(gone_at);
        })?;
        // Nobody asks for its files again, and a list of a million files would stay in the database for good.
        self.store
            .write(|write| write.forget_files(&record.id, gone_at))?;
        steps::reached("keep.closed");
        files::remove(&self.home.kept_proof(&record.id))
    }

    /// Closes the record of something that is gone already. One that may still be there is left alone and named.
    async fn finish_without_proof(&self, record: &mut Record) -> Result<(), Refusal> {
        let kept = kept_of(record)?;
        let (what, region) = (kept.what, kept.region.clone());
        let is_gone = match &kept.provider_id {
            Some(id) => {
                let since = kept.made_at.unwrap_or(record.created_at);
                self.is_gone(what, id, &kept.parts, since).await?
            }
            // The program most likely stopped before it wrote the proof, and so before it asked the provider.
            None => {
                let all = self.shown(what, &region).await?;
                let waited = self.clock.now().duration_since(record.created_at);
                waited > LATE && !all.iter().any(|one| one.tag.as_ref() == Some(&record.id))
            }
        };
        if is_gone {
            let had_come = kept.provider_id.is_some();
            let now = self.clock.now();
            return self.keep(record, |kept| {
                kept.state = KeptState::Gone;
                kept.gone_at = Some(now);
                if !had_come {
                    kept.made_at = None;
                }
            });
        }
        Err(Refusal::new(
            Cause::NotOurs,
            format!(
                "Nothing on this computer proves that anyrig made {} {}, so it does not delete it: {} is missing \
                 or cannot be read",
                what.word(),
                record.id,
                self.home.kept_proof(&record.id).display()
            ),
            format!(
                "Delete it in the provider's own console: {}, account {}, region {region}. Its tag is {}",
                record.account.provider, record.account.account_id, record.id
            ),
        ))
    }

    /// Deletes exactly what the proof names, while the database cannot say anything about it.
    async fn by_proof(&self, id: &RecordId, files: Option<u64>) -> Result<(), Refusal> {
        let mut proof = match KeptProof::read(self.home, id)? {
            FoundKept::Whole(proof) => *proof,
            FoundKept::Unreadable => return Err(unreadable(self.home, id)),
            FoundKept::Missing => return Err(not_kept(id)),
        };
        self.same_account(&proof.account_id).await?;
        let Some(made) = self.made(&mut proof).await? else {
            return Ok(());
        };
        let files = match proof.what {
            What::Bucket => self.agreed_files_in(&made.id, &proof.name, files).await?,
            _ => Files::Stay,
        };
        self.delete_and_wait(&proof, &made, files).await
    }

    /// The proof has to name what the record names. Of two different ones nobody knows which is ours.
    fn is_same(&self, record: &Record, proof: &KeptProof) -> Result<(), Refusal> {
        let kept = kept_of(record)?;
        let made = proof.made.as_ref();
        // The proof is written first, so only the record may lack the provider's ID.
        let same_thing = kept
            .provider_id
            .as_ref()
            .is_none_or(|id| made.is_some_and(|made| made.id == *id && made.parts == kept.parts));
        let same_place = proof.what == kept.what
            && proof.provider == record.account.provider
            && proof.account_id == record.account.account_id
            && proof.region == kept.region;
        if same_thing && same_place {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::NotOurs,
            format!(
                "The proof of {} in {} names another thing than its record, so anyrig deletes neither",
                record.id,
                self.home.kept_proof(&record.id).display()
            ),
            format!(
                "Look for both in the provider's own console: {}",
                proof.place()
            ),
        ))
    }

    /// What the provider made for this proof. When its answer was lost, it is looked for by its tag. `None` when it
    /// does not show, and so much time has passed that it does not come any more.
    async fn made(&self, proof: &mut KeptProof) -> Result<Option<MadeKept>, Refusal> {
        if let Some(made) = &proof.made {
            return Ok(Some(made.clone()));
        }
        if let Some(shown) = self.by_tag(proof).await? {
            let made = MadeKept {
                id: shown.id,
                parts: shown.parts,
                made_at: shown.made_at.unwrap_or(proof.asked_at),
            };
            proof.made = Some(made.clone());
            proof.write(self.home)?;
            return Ok(Some(made));
        }
        let waited = self.clock.now().duration_since(proof.asked_at);
        if waited > LATE {
            return Ok(None);
        }
        Err(Refusal::new(
            Cause::CannotTell,
            format!(
                "The provider does not show {} {} yet, and it may still come",
                proof.what.word(),
                proof.kept
            ),
            "Its cost stays set aside. Try again in a few minutes",
        ))
    }

    /// Whether exactly this thing may be deleted: the provider shows it with its tag now. A bucket is asked for by a
    /// name, and somebody else can have that name once it is gone. So one that the account does not show stays as it
    /// is. The ID of a snapshot or an image is never used twice, and its parts can bill after it is gone.
    async fn is_certain(&self, proof: &KeptProof, made: &MadeKept) -> Result<bool, Refusal> {
        match self.look(proof.what, &proof.region, &made.id).await? {
            Some(shown) if shown.tag.as_ref() == Some(&proof.kept) => Ok(true),
            Some(_) => Err(not_certain(proof)),
            None => Ok(proof.what != What::Bucket),
        }
    }

    async fn delete_and_wait(
        &self,
        proof: &KeptProof,
        made: &MadeKept,
        files: Files,
    ) -> Result<(), Refusal> {
        let (what, word) = (proof.what, proof.what.word());
        let mut was_asked = false;
        for _ in 0..TRIES {
            // Asked again each time: a lost answer and a deletion that hangs look the same from here.
            if self
                .is_gone(what, &made.id, &made.parts, made.made_at)
                .await?
            {
                return Ok(());
            }
            if !self.is_certain(proof, made).await? {
                self.clock.sleep(PAUSE).await;
                continue;
            }
            if what == What::Bucket {
                self.empty(&made.id, proof, files).await?;
            }
            let asked = self.ask_to_delete(what, &made.id, &made.parts).await?;
            if !was_asked {
                was_asked = true;
                steps::reached("keep.delete-asked");
            }
            match asked {
                Err(failure) if !failure.may_have_happened() => return Err(failure.into()),
                _ => {}
            }
            if self
                .is_gone(what, &made.id, &made.parts, made.made_at)
                .await?
            {
                return Ok(());
            }
            self.clock.sleep(PAUSE).await;
        }
        if !was_asked {
            return Err(Refusal::new(
                Cause::CannotTell,
                format!(
                    "The provider does not show {word} {} in the account, and does not say that it is gone either. \
                     So anyrig did not ask to delete it",
                    made.id
                ),
                format!(
                    "Look for it in the provider's own console: {}",
                    proof.place()
                ),
            ));
        }
        Err(Refusal::new(
            Cause::CannotTell,
            format!(
                "The provider has not finished deleting {word} {}, so it may still cost money",
                made.id
            ),
            "Try again in a few minutes. A rule of the account can also hold deleted things back",
        ))
    }

    /// Refuses a snapshot that an image stands on. The provider would refuse it too, and only after the record says
    /// that it is being deleted.
    fn is_not_in_use(&self, record: &Record) -> Result<(), Refusal> {
        let kept = kept_of(record)?;
        let Some(id) = &kept.provider_id else {
            return Ok(());
        };
        let open = self.store.list(true)?.sound;
        let user = open.iter().find(|one| {
            one.id != record.id && one.kept().is_some_and(|its| its.parts.contains(id))
        });
        user.map_or(Ok(()), |user| {
            Err(Refusal::new(
                Cause::InUse,
                format!(
                    "Image {} stands on {} {}",
                    user.name,
                    kept.what.word(),
                    record.name
                ),
                format!("Delete the image first: anyrig image rm {}", user.id),
            ))
        })
    }

    async fn agreed_files(&self, record: &Record, files: Option<u64>) -> Result<Files, Refusal> {
        let Some(id) = kept_of(record)?.provider_id.clone() else {
            return Ok(Files::Stay);
        };
        self.same_account(&record.account.account_id).await?;
        self.agreed_files_in(&id, &record.name, files).await
    }

    /// Which files go with it: as many as the person saw. Another number is refused, because what came in between is
    /// not what they agreed to lose. What comes after this look stays, by its time.
    async fn agreed_files_in(
        &self,
        bucket: &str,
        name: &str,
        files: Option<u64>,
    ) -> Result<Files, Refusal> {
        if self.buckets()?.bucket_is_gone(bucket).await? {
            return Ok(Files::Stay);
        }
        let now = self.look_into(bucket, "", None).await?;
        if files.unwrap_or(0) == now.files {
            return Ok(now.newest.map_or(Files::Stay, Files::Until));
        }
        let many = count(usize::try_from(now.files).unwrap_or(usize::MAX), "file");
        Err(Refusal::new(
            Cause::InTheWay,
            format!("Bucket {name} holds {many}, and they would be lost"),
            format!(
                "Look at them: anyrig bucket show {name}. To delete them with it, say how many: --files {}",
                now.files
            ),
        ))
    }
}
