//! Ending a server.

use anyrig_base::{
    proof::{Found, Made, Proof, unreadable},
    steps,
};
use anyrig_caps::{cost_of, cost_so_far, sum};
use anyrig_provider_contract::OwnEnd;
use anyrig_store::{Damaged, Row};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::{Body, CopyOutcome, Record},
    server::{EndedHow, LATE, SavesCost, Server, ServerState},
};
use jiff::Timestamp;

use crate::{
    Lifecycle, PAUSE, asked_at, not_a_server, proof::not_certain, reservation_mut, reservation_of,
    server_mut,
};

/// When a server that is gone now did end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// It was still there, and this ended it.
    Now,
    /// It had ended before, or it never came.
    Before,
}

impl Lifecycle<'_> {
    /// Ends a server and returns once the provider says that it is gone. A server that is already gone
    /// counts as ended. It reads only this server's record, so another damaged record never stops it. Without
    /// a record, as after the database was lost, the proof alone is enough.
    pub async fn end(&self, id: &RecordId) -> Result<Ended, Refusal> {
        let _lock = self.lock(id.as_str()).await?;
        // Only here does somebody ask for it. A note that cannot be written never keeps a server alive.
        let _ = self.store.end_was_asked(id, self.clock.now());
        match self.store.get(id)? {
            None => self.end_unrecorded(id).await,
            Some(Row::Damaged(damaged)) => self.end_damaged(id, &damaged).await,
            Some(Row::Sound(record)) => {
                let mut record = *record;
                if record.owner != *self.node {
                    return Err(another_computers(id, record.owner.as_str()));
                }
                match server_mut(&mut record)?.state {
                    // A program may have stopped between closing the record and removing the proof.
                    ServerState::Gone => self.forget(id).await.map(|()| Ended::Before),
                    _ => self.finish(&mut record).await,
                }
            }
        }
    }

    /// Ends the server of a record this program holds the lock of.
    pub(crate) async fn finish(&self, record: &mut Record) -> Result<Ended, Refusal> {
        self.same_account(&record.account.account_id).await?;
        let Some(mut proof) = self.proof_of(record)? else {
            return self.finish_without_proof(record).await;
        };
        let Some(made) = self.made(&mut proof).await? else {
            let (spent, gone_at) = (self.reserved(record)?, self.latest_end(record)?);
            self.close(record, gone_at, spent).await?;
            return Ok(Ended::Before);
        };
        let runs = self.still_runs(&proof, &made).await?;
        let is_there = runs || self.stays_there(&proof, &made).await?;
        let went_early = !is_there && self.went_early(server_mut(record)?);
        let how = self.how_it_ends(record, &made.id, (runs, is_there)).await?;
        let now = self.clock.now();
        self.keep(record, |server| {
            server.taking.ended_how = Some(how);
            server.is_end_unknown |= went_early;
            if is_there && now.duration_since(server.reserved_end) > LATE {
                // Its own end did not work, so if this one breaks off, nobody can tell later how long it ran.
                server.after_end_per_hour = None;
            }
            server.state = ServerState::Ending;
            server.provider_id = Some(made.id.clone());
            server.parts.clone_from(&made.parts);
            server.started_at = Some(made.started_at);
        })?;
        steps::reached("end.recorded");
        self.end_and_wait(&proof.server, &made.id, &made.parts)
            .await?;
        steps::reached("end.gone");
        let gone_at = if is_there {
            self.clock.now()
        } else {
            self.latest_end(record)?
        };
        self.close(record, gone_at, None).await?;
        Ok(ended(is_there))
    }

    /// Closes the record of a server that is gone already. One that may still run is left alone and named.
    async fn finish_without_proof(&self, record: &mut Record) -> Result<Ended, Refusal> {
        let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
        let (id, parts) = (server.provider_id.clone(), server.parts.clone());
        if let Some(id) = &id {
            if self.is_gone(&record.id, id, &parts).await? {
                let how = self.how_it_ended(server, id).await;
                let gone_at = self.latest_end(record)?;
                server_mut(record)?.taking.ended_how = Some(how);
                self.close(record, gone_at, None).await?;
                return Ok(Ended::Before);
            }
        } else if self
            .provider
            .find(&record.id, &server.region)
            .await?
            .is_empty()
        {
            // Its start stopped before it wrote the proof, and most likely before it asked the provider.
            if self.clock.now() <= server.reserved_end
                || self
                    .provider
                    .may_still_come(&record.id, &server.region)
                    .await?
            {
                return Err(not_seen(&record.id));
            }
            let (spent, gone_at) = (self.reserved(record)?, self.latest_end(record)?);
            self.close(record, gone_at, spent).await?;
            return Ok(Ended::Before);
        }
        let region = Some(server.region.as_str());
        Err(self.no_proof(&record.id, &record.account, region, id.as_deref()))
    }

    /// Ends the server of a record that cannot be read. Its proof says which one it is.
    async fn end_damaged(&self, id: &RecordId, damaged: &Damaged) -> Result<Ended, Refusal> {
        if damaged.owner != self.node.as_str() {
            return Err(another_computers(id, &damaged.owner));
        }
        if !damaged.open {
            return self.forget(id).await.map(|()| Ended::Before);
        }
        let provider_id = damaged.provider_id.as_deref();
        let ended = if let Some(mut proof) = self.read_proof(id)? {
            let known = proof.made.as_ref().map(|made| made.id.as_str());
            if proof.account_id != damaged.account.account_id
                || (provider_id.is_some() && provider_id != known)
            {
                return Err(self.another_server(&proof));
            }
            self.end_by_proof(&mut proof).await?
        } else {
            self.same_account(&damaged.account.account_id).await?;
            // Nothing says which disks it had, so where they can bill on, nobody can tell that all is gone.
            let is_gone = match provider_id {
                Some(provider_id) if !self.provider.abilities().bills_after_own_end => {
                    self.is_gone(id, provider_id, &[]).await?
                }
                _ => false,
            };
            if !is_gone {
                return Err(self.no_proof(id, &damaged.account, None, provider_id));
            }
            Ended::Before
        };
        self.store
            .write(|write| write.close_damaged(id, self.clock.now()))?;
        steps::reached("end.closed");
        self.forget(id).await?;
        Ok(ended)
    }

    /// Ends a server that the database knows nothing about.
    async fn end_unrecorded(&self, id: &RecordId) -> Result<Ended, Refusal> {
        let mut proof = match Proof::read(self.home, id)? {
            Found::Whole(proof) => *proof,
            Found::Unreadable => return Err(unreadable(self.home, id)),
            Found::Missing => {
                return Err(Refusal::new(
                    Cause::NotFound,
                    format!("There is no server {id}"),
                    "Look at the list of servers: anyrig ps",
                ));
            }
        };
        let ended = self.end_by_proof(&mut proof).await?;
        self.forget(id).await?;
        Ok(ended)
    }

    /// Ends exactly the server that the proof names.
    async fn end_by_proof(&self, proof: &mut Proof) -> Result<Ended, Refusal> {
        self.same_account(&proof.account_id).await?;
        let Some(made) = self.made(proof).await? else {
            return Ok(Ended::Before);
        };
        let is_there =
            self.still_runs(proof, &made).await? || self.stays_there(proof, &made).await?;
        self.end_and_wait(&proof.server, &made.id, &made.parts)
            .await?;
        Ok(ended(is_there))
    }

    /// How a server of which nothing is left soon came to its end. It is written down before that, so it stays also
    /// when this breaks off and another program ends the rest.
    async fn how_it_ends(
        &self,
        record: &Record,
        provider_id: &str,
        (runs, is_there): (bool, bool),
    ) -> Result<EndedHow, Refusal> {
        let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
        if let Some(known) = server.taking.ended_how {
            return Ok(known);
        }
        if runs {
            return Ok(EndedHow::ByYou);
        }
        Ok(match self.how_it_ended(server, provider_id).await {
            EndedHow::TakenBack => EndedHow::TakenBack,
            // It stood still and billed on, and it goes only now.
            _ if is_there => EndedHow::ByYou,
            how => how,
        })
    }

    /// What the provider made for this proof. When the answer to the start was lost, it is looked for by its
    /// tag and written down. `None` when nobody ever saw it and its time is over.
    async fn made(&self, proof: &mut Proof) -> Result<Option<Made>, Refusal> {
        if let Some(made) = &proof.made {
            return Ok(Some(made.clone()));
        }
        match self
            .provider
            .find(&proof.server, &proof.region)
            .await?
            .as_slice()
        {
            [machine] if self.fits(proof, machine) => self.claim(proof, machine).map(Some),
            // It may still show up, but never past the end it was asked for with.
            [] if self.clock.now() > proof.asked_end
                && !self
                    .provider
                    .may_still_come(&proof.server, &proof.region)
                    .await? =>
            {
                Ok(None)
            }
            [] => Err(not_seen(&proof.server)),
            _ => Err(not_certain(proof)),
        }
    }

    /// Whether the server of this proof, which does not run, still costs money as a server. Where only a call from
    /// inside ends one, a server that has stopped is still there, also past its end. Without ssh there is nothing that
    /// could only stop.
    async fn stays_there(&self, proof: &Proof, made: &Made) -> Result<bool, Refusal> {
        let own_end = self.provider.abilities().own_end;
        let stays = own_end == OwnEnd::ByCallFromInside && !self.is_linked();
        Ok(stays && !self.is_gone(&proof.server, &made.id, &made.parts).await?)
    }

    /// Whether the server of this proof still runs. Refuses when the one with its ID has another tag, or says itself
    /// that it belongs to another record.
    pub(crate) async fn still_runs(&self, proof: &Proof, made: &Made) -> Result<bool, Refusal> {
        match self.provider.look(&made.id).await? {
            None => Ok(false),
            Some(machine)
                if machine.tag.as_ref() == Some(&proof.server)
                    && !self.is_anothers(proof, &made.id).await? =>
            {
                Ok(true)
            }
            Some(_) => Err(not_certain(proof)),
        }
    }

    /// Whether the provider says that this server and its parts are gone.
    pub(crate) async fn is_gone(
        &self,
        id: &RecordId,
        provider_id: &str,
        parts: &[String],
    ) -> Result<bool, Refusal> {
        let since = asked_at(id);
        Ok(self.provider.is_gone(provider_id, parts, since).await?)
    }

    async fn end_and_wait(
        &self,
        id: &RecordId,
        provider_id: &str,
        parts: &[String],
    ) -> Result<(), Refusal> {
        let (begun, takes) = (self.clock.now(), self.takes());
        for attempt in 0..self.tries() {
            // Asked again each time: a lost answer and a deletion that hangs look the same from here.
            let asked = self.provider.end(provider_id, parts).await;
            if attempt == 0 {
                steps::reached("end.asked");
            }
            match asked {
                Err(failure) if !failure.may_have_happened() => return Err(failure.into()),
                _ => {}
            }
            if self.is_gone(id, provider_id, parts).await? {
                return Ok(());
            }
            self.clock.sleep(PAUSE).await;
            // The answers take their time too, and nobody holds a server's lock for longer than this.
            if self.clock.now().duration_since(begun) >= takes {
                break;
            }
        }
        Err(Refusal::new(
            Cause::CannotTell,
            format!(
                "The provider has not finished ending {}, so it may still cost money",
                [&[provider_id.to_owned()], parts].concat().join(" with ")
            ),
            "Try again in a few minutes",
        ))
    }

    /// What is set aside for it until its end.
    pub(crate) fn reserved(&self, record: &Record) -> Result<Option<Usd>, Refusal> {
        let mut reservation = reservation_of(self.store.list(true)?.sound, &record.id);
        Ok(reservation
            .as_mut()
            .and_then(reservation_mut)
            .map(|reservation| reservation.amount))
    }

    /// The latest moment a server that ended by itself can have run to. Its reserved end and not its proved
    /// one, because a program that died in the middle of an extend may have moved the end already.
    /// Where something bills on after that end, the provider gets a while to carry the end out, because the
    /// server bills in full until then. Without a price for what stays it is this moment, so the cost written
    /// down is too high rather than too low.
    ///
    /// What ends a machine without ssh is a program there, and the person's own commands can end that one. So when
    /// such a machine is found gone after its end, nobody knows when it went. It counts until now, or as long as
    /// the provider lets any machine run, and the record says that the time is not known.
    pub(crate) fn latest_end(&self, record: &mut Record) -> Result<Timestamp, Refusal> {
        let (now, asked_at) = (self.clock.now(), record.created_at);
        let server = server_mut(record)?;
        if self.went_early(server) {
            server.is_end_unknown = true;
            return Ok(now);
        }
        if self.is_linked() && server.started_at.is_some() && now > server.reserved_end {
            server.is_end_unknown = true;
            let from = server.started_at.unwrap_or(asked_at);
            let longest = self.provider.limits().longest;
            let last = longest.and_then(|longest| from.checked_add(longest).ok());
            return Ok(last.map_or(now, |last| now.min(last.max(server.reserved_end))));
        }
        let end = if !self.provider.abilities().bills_after_own_end {
            server.reserved_end
        } else if server.after_end_per_hour.is_some() {
            server.reserved_end.checked_add(LATE).unwrap_or(now)
        } else {
            now
        };
        Ok(end.min(now))
    }

    /// Whether a server that is gone now went before its planned end, with nobody here asking for that: the provider
    /// took it back, or somebody ended it elsewhere. It ran until now at the latest.
    pub(crate) fn went_early(&self, server: &Server) -> bool {
        server.state == ServerState::Proved
            && self.clock.now() < server.proved_end.unwrap_or(server.reserved_end)
    }

    /// Closes the record and gives back what was reserved and not spent, as one change. `spent` is worked
    /// out from the server's time when it is not given, with what stayed of it since `gone_at`. Its commands
    /// and copies end with it. The key goes after that and the proof last: a program that stops in between
    /// leaves a proof whose record is closed, and what it belongs to is safe to remove.
    pub(crate) async fn close(
        &self,
        record: &mut Record,
        gone_at: Timestamp,
        spent: Option<Usd>,
    ) -> Result<(), Refusal> {
        let now = self.clock.now();
        // A copy may have begun since the record was read.
        let copied = self.store.copied(&record.id)?;
        let server = server_mut(record)?;
        // What the saves of its jobs cost stays apart, because only a later look at them tells it.
        let never_had_a_job = server.job.is_some();
        (server.beside.copied, server.beside.saves) = (copied, SavesCost::default());
        let spent = match (spent, server.started_at) {
            (Some(spent), _) => spent,
            (None, Some(started_at)) => {
                let ran = cost_so_far(server, started_at, gone_at)?;
                // What stayed of it has billed on until this moment.
                let stayed = server.after_end_per_hour.filter(|_| now > gone_at);
                let stayed = stayed.map(|hour| cost_of(hour, gone_at, now)).transpose()?;
                sum([ran, stayed.unwrap_or(Usd::ZERO)].into_iter())?
            }
            (None, None) => Usd::ZERO,
        };
        server.state = ServerState::Gone;
        server.gone_at = Some(gone_at);
        record.changed_at = now;
        // It also removes what a killed copy has left on this computer. That never keeps a server open.
        let _ = anyrig_access::settle_copies(self.home, self.store, self.node, now);
        self.forget_job(record);
        self.store.write(|write| {
            write.put(record)?;
            if never_had_a_job {
                write.forget_saves_sent(&record.id)?;
            }
            let open = write.list(true)?.sound;
            for mut work in open.iter().cloned() {
                let ended_at = Some(gone_at.max(work.created_at));
                match &mut work.body {
                    Body::Run(run) if run.server == record.id => run.ended_at = ended_at,
                    Body::Copy(copy) if copy.server == record.id => {
                        copy.ended_at = ended_at;
                        copy.outcome = Some(CopyOutcome::NotKnown);
                    }
                    _ => continue,
                }
                work.changed_at = now;
                write.put(&work)?;
            }
            let Some(mut reservation) = reservation_of(open, &record.id) else {
                return Ok(());
            };
            if let Some(body) = reservation_mut(&mut reservation) {
                body.spent = Some(spent);
            }
            reservation.changed_at = now;
            write.put(&reservation)
        })?;
        steps::reached("end.closed");
        self.forget(&record.id).await
    }
}

const fn ended(was_there: bool) -> Ended {
    if was_there { Ended::Now } else { Ended::Before }
}

fn not_seen(id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::CannotTell,
        format!("The provider does not show server {id} yet, and it may still start"),
        "Its money stays reserved until its end. Try again in a few minutes",
    )
}

pub(crate) fn another_computers(id: &RecordId, owner: &str) -> Refusal {
    Refusal::new(
        Cause::NotOurs,
        format!("Server {id} belongs to another computer, {owner}"),
        "Do it on that computer",
    )
}
