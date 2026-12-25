//! Comparing the records with what the provider says, and cleaning up after a program that stopped halfway. It
//! runs before anything that a person asks for changes something, and again and again in the service.

use std::{collections::BTreeSet, time::Duration};

use anyrig_base::{
    lock::Lock,
    proof::{Found, Proof, unreadable},
    together::together,
};
use anyrig_provider_contract::OwnEnd;
use anyrig_store::{Damaged, Row};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::{EndedHow, LATE, ServerState},
};
use jiff::Timestamp;
use tokio::time::timeout;

use crate::{AtWork, Lifecycle, not_a_server, one_look::Seen, own_end::Made, server_mut};

/// What was done about one open server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It runs as its record says.
    Fine,
    /// Another program is at work on it.
    Busy,
    /// The provider said nothing, or refused to answer, so nobody knows how it stands. Nothing was changed.
    NoAnswer(Refusal),
    /// Its start or its end had stopped halfway. It was ended and is gone.
    Ended,
    /// It had ended by itself, and its record is closed now.
    HadEnded,
    /// The provider took it back, and its record is closed now.
    TakenBack,
    /// It was gone before its planned end, and nobody here had ended it. Its record is closed now.
    WentEarly,
    /// Its provider does not show that it runs, so its own end would not come. It is named and left alone until
    /// that end, because the work of a person lies on it.
    NotRunning(Refusal),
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

/// How far recovery goes.
#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    /// How long it waits for the provider's answer about one server.
    pub answer: Duration,
    /// Servers that somebody is about to end anyway.
    pub without: &'a [RecordId],
}

/// What is left to look at once everything that has to end was settled.
#[derive(Debug)]
pub struct Rest {
    /// Those that should run as their records say.
    well: Vec<Record>,
    /// The proofs that the first part has settled or named.
    proofs: BTreeSet<RecordId>,
}

impl Outcome {
    /// Whether the provider was no help, or something is wrong with the server or its record.
    fn of_a_refusal(why: Refusal) -> Self {
        match why.cause {
            Cause::Unreachable
            | Cause::RateLimited
            | Cause::NoLogin
            | Cause::LoginExpired
            | Cause::NotAllowed => Self::NoAnswer(why),
            _ => Self::Unsettled(why),
        }
    }
}

impl Lifecycle<'_> {
    /// Looks at every open server of this provider and this login that this computer owns, all of them at once.
    /// One that cannot be settled never stops the others, and neither does one that the provider says nothing
    /// about.
    pub async fn recover(&self, look: Look<'_>) -> Result<Vec<Recovered>, Refusal> {
        let (mut recovered, rest) = self.recover_ends(look).await?;
        recovered.extend(self.recover_rest(rest, look).await?);
        Ok(recovered)
    }

    /// The first part of it: every server whose end is near or over, every start or end that stopped halfway, and
    /// what needs no provider. No call in here waits for a look. Whoever has several logins does this part for all
    /// of them before the other part for any.
    pub async fn recover_ends(&self, look: Look<'_>) -> Result<(Vec<Recovered>, Rest), Refusal> {
        let records = self.store.list(true)?;
        let ours = records.sound.into_iter().filter(|record| {
            record.server().is_some()
                && record.owner == *self.node
                && !look.without.contains(&record.id)
                && self.is_ours(&record.account.provider, &record.account.profile)
        });
        let (well, due) = ours.partition(|record| self.can_be_well(record));
        let mut recovered = self.settle_all(due, &Seen::default(), look).await;
        // The record of a command, of a copy, of money that was set aside or of one of the person's own servers can
        // end no server.
        let servers = records.damaged.into_iter();
        for damaged in servers.filter(Damaged::may_be_a_server) {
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
        // Those whose servers are gone. Only their keys are left here.
        let mut proofs = BTreeSet::new();
        for id in self.home.proofs()? {
            if self.store.get(&id)?.is_some_and(|row| !row.is_open()) {
                proofs.insert(id);
            }
        }
        recovered.extend(self.settle_proofs(&proofs, look).await);
        Ok((recovered, Rest { well, proofs }))
    }

    /// The other part: one look at all that should be well, and what no record belongs to.
    pub async fn recover_rest(
        &self,
        rest: Rest,
        look: Look<'_>,
    ) -> Result<Vec<Recovered>, Refusal> {
        let seen = self.look_at_all(&rest.well, look.answer).await;
        let mut recovered = self.settle_all(rest.well, &seen, look).await;
        let proofs = self.home.proofs()?.into_iter();
        let proofs = proofs.filter(|id| !rest.proofs.contains(id)).collect();
        recovered.extend(self.settle_proofs(&proofs, look).await);
        Ok(recovered)
    }

    async fn settle_all(
        &self,
        records: Vec<Record>,
        seen: &Seen,
        look: Look<'_>,
    ) -> Vec<Recovered> {
        let settled = records.iter().map(|record| async {
            let outcome = match seen.silent(&record.id) {
                Some(why) => Outcome::NoAnswer(why.clone()),
                None => match self.settle(&record.id, seen, look.answer).await {
                    // Its proof is still there too, so it is tried again with the proofs and named there.
                    Err(why) if why.cause == Cause::KeyLeft => return None,
                    outcome => outcome.unwrap_or_else(Outcome::of_a_refusal),
                },
            };
            Some(Recovered {
                id: record.id.to_string(),
                outcome,
            })
        });
        let settled = together(settled.collect()).await;
        settled.into_iter().flatten().collect()
    }

    async fn settle_proofs(&self, proofs: &BTreeSet<RecordId>, look: Look<'_>) -> Vec<Recovered> {
        let left = proofs.iter().filter(|id| !look.without.contains(id));
        let left = left.map(|id| async {
            let settled = self.settle_proof(id, look.answer).await;
            let outcome = match settled {
                Err(why) if why.cause == Cause::KeyLeft => Some(Outcome::KeyLeft(why)),
                outcome => outcome.unwrap_or_else(|why| Some(Outcome::of_a_refusal(why))),
            };
            outcome.map(|outcome| Recovered {
                id: id.to_string(),
                outcome,
            })
        });
        let left = together(left.collect()).await;
        left.into_iter().flatten().collect()
    }

    /// The provider's answer to a question that changes nothing, when it comes in time.
    pub(crate) async fn in_time<T>(
        &self,
        answer: Duration,
        question: impl Future<Output = Result<T, Refusal>>,
    ) -> Result<T, Refusal> {
        let answered = timeout(answer, question).await.unwrap_or_else(|_| {
            Err(Refusal::new(
                Cause::Unreachable,
                format!(
                    "{} did not answer within {} seconds",
                    self.provider.name(),
                    answer.as_secs().max(1)
                ),
                "Check this computer's network, then try again",
            ))
        });
        answered.map_err(|why| match why.cause {
            // A question whose answer was lost changed nothing, so it is as if nobody had been asked.
            Cause::CannotTell => Refusal {
                cause: Cause::Unreachable,
                ..why
            },
            _ => why,
        })
    }

    /// Whether the open provider, with its login, is the one that this server was started with.
    fn is_ours(&self, provider: &str, profile: &str) -> bool {
        let own = self.provider.profile();
        provider == self.provider.name() && own.is_none_or(|own| own == profile)
    }

    /// A proof whose record is closed is removed, and the key with it. One that no record belongs to is what
    /// is left after the database was lost: its server may be in use, so it is named and never ended here.
    async fn settle_proof(
        &self,
        id: &RecordId,
        answer: Duration,
    ) -> Result<Option<Outcome>, Refusal> {
        if self.store.get(id)?.is_some_and(|row| row.is_open()) {
            return Ok(None);
        }
        let Some(_lock) = Lock::try_take_to_look(&self.home.lock(id.as_str()))? else {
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
        let is_over = async {
            self.same_account(&proof.account_id).await?;
            self.is_over(&proof).await
        };
        if self.in_time(answer, is_over).await? {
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
        let (tag, region) = (&proof.server, &proof.region);
        Ok(is_late
            && self.provider.find(tag, region).await?.is_empty()
            && !self.provider.may_still_come(tag, region).await?)
    }

    /// The same for one server, for whoever has to know whether it still runs. Nothing else is looked at.
    pub async fn recover_one(&self, id: &RecordId, answer: Duration) -> Result<Outcome, Refusal> {
        self.settle(id, &Seen::default(), answer).await
    }

    /// Brings one open server in line with what its provider says, which gets this long to answer. One whose end
    /// passed long ago is ended.
    async fn settle(
        &self,
        id: &RecordId,
        seen: &Seen,
        answer: Duration,
    ) -> Result<Outcome, Refusal> {
        let Some(_lock) = Lock::try_take_to_look(&self.home.lock(id.as_str()))? else {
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
                let is_left = match &server.job {
                    Some(job) => AtWork::is_left(self.home, job)?,
                    None => false,
                };
                let (parts, reserved, proved) =
                    (server.parts.clone(), server.reserved_end, server.proved_end);
                let price = server.price_per_hour;
                let is_gone = async {
                    self.same_account(&record.account.account_id).await?;
                    self.is_gone(id, &provider_id, &parts).await
                };
                if self.in_time(answer, is_gone).await? {
                    let how = self.how_it_ended(server, &provider_id).await;
                    return self.close_gone(&mut record, how).await;
                }
                let is_late = self.clock.now().duration_since(reserved) > LATE;
                if is_late || is_left {
                    // Its own end did not work, or its job died, so nothing else will ever end it.
                    return self.finish_the_rest(&mut record).await;
                }
                if !has_proof {
                    // Said while there is time left to end it by hand.
                    let region = Some(server.region.as_str());
                    return Err(self.no_proof(id, &record.account, region, Some(&provider_id)));
                }
                // Where a disk or an address bills on, a server that is over is ended at once, although money is
                // set aside for longer: the provider may have taken it back, or its later end was never set.
                if self.provider.abilities().bills_after_own_end {
                    let runs = async { Ok(self.provider.look(&provider_id).await?.is_some()) };
                    if !self.in_time(answer, runs).await? {
                        return self.finish_the_rest(&mut record).await;
                    }
                }
                let still = self.if_it_stands_still(&mut record, &provider_id, answer);
                if let Some(outcome) = still.await? {
                    return Ok(outcome);
                }
                // A provider keeps an end in steps, and then it is up to one step sooner.
                let is_moved = proved.is_none_or(|end| reserved.duration_since(end) >= self.step());
                if is_moved {
                    // An extend stopped halfway, or could not say which end holds. The server knows it.
                    let made = Made {
                        id,
                        provider_id: &provider_id,
                        parts: &parts,
                        price,
                    };
                    let end = match self.provider.abilities().own_end {
                        // It is the server that settles this, over ssh, and that has limits of its own.
                        OwnEnd::ByTimerInside | OwnEnd::ByCallFromInside => {
                            self.settled_end(made).await?
                        }
                        _ => self.in_time(answer, self.settled_end(made)).await?,
                    };
                    self.take_over_end(&mut record, end.filter(|end| *end <= reserved))?;
                }
                Ok(Outcome::Fine)
            }
            _ => {
                // What follows changes something, and nothing cuts that off. So it begins only with a provider
                // that answers.
                let asked = self.same_account(&record.account.account_id);
                self.in_time(answer, asked).await?;
                self.finish_the_rest(&mut record).await
            }
        }
    }

    /// What becomes of a server that cannot end itself, because it does not run. Nothing for every other one.
    async fn if_it_stands_still(
        &self,
        record: &mut Record,
        provider_id: &str,
        answer: Duration,
    ) -> Result<Option<Outcome>, Refusal> {
        // One without ssh cannot stand still. It is there, as its provider has just said, or it is gone.
        if self.provider.abilities().own_end != OwnEnd::ByCallFromInside
            || self.is_linked()
            || self.can_call(record, provider_id, answer).await?
        {
            return Ok(None);
        }
        // One that was taken back goes on when the provider wants, or never, and its disk bills until then. A person
        // was told so before the start.
        if self.was_taken_back(provider_id).await {
            return self.finish_the_rest(record).await.map(Some);
        }
        let why = self.not_running(&record.id, provider_id);
        Ok(Some(Outcome::NotRunning(why)))
    }

    /// Writes down that a server is gone that nobody here ended, and how.
    async fn close_gone(&self, record: &mut Record, how: EndedHow) -> Result<Outcome, Refusal> {
        let gone_at = self.latest_end(record)?;
        server_mut(record)?.taking.ended_how = Some(how);
        self.close(record, gone_at, None).await?;
        Ok(match how {
            EndedHow::TakenBack => Outcome::TakenBack,
            EndedHow::WentEarly => Outcome::WentEarly,
            _ => Outcome::HadEnded,
        })
    }

    /// The end that the server itself holds, once it was asked.
    fn take_over_end(&self, record: &mut Record, end: Option<Timestamp>) -> Result<(), Refusal> {
        match end.filter(|_| self.is_linked()) {
            Some(end) => self.settle_reservation(record, end),
            None => self.keep(record, |server| {
                server.proved_end = end.or(server.proved_end)
            }),
        }
    }

    async fn finish_the_rest(&self, record: &mut Record) -> Result<Outcome, Refusal> {
        self.finish(record).await?;
        let how = record.server().and_then(|server| server.taking.ended_how);
        Ok(if how == Some(EndedHow::TakenBack) {
            Outcome::TakenBack
        } else {
            Outcome::Ended
        })
    }

    /// Whether this server, which ends itself by a call from inside, still runs and can make that call. It writes
    /// down since when it cannot, so that everybody who reads the records sees it.
    async fn can_call(
        &self,
        record: &mut Record,
        provider_id: &str,
        answer: Duration,
    ) -> Result<bool, Refusal> {
        let can = async { Ok(self.provider.ends_from_inside(provider_id).await?) };
        let can = self.in_time(answer, can).await?;
        let known = record.server().and_then(|server| server.not_running_since);
        if can == known.is_some() {
            let since = (!can).then(|| self.clock.now());
            self.keep(record, |server| server.not_running_since = since)?;
        }
        Ok(can)
    }

    /// The refusal for a server that can end itself only while it runs, and that its provider does not show
    /// running.
    pub(crate) fn not_running(&self, id: &RecordId, provider_id: &str) -> Refusal {
        Refusal::new(
            Cause::EndNotProved,
            format!(
                "{} does not show that server {id} runs ({provider_id} there), so it cannot end itself at its \
                 time, and its disk may bill on",
                self.provider.name()
            ),
            format!("End it now, with every file on it: anyrig down {id}"),
        )
    }
}
