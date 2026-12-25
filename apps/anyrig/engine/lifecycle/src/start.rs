//! Starting a server.

use std::time::Instant;

use anyrig_base::{files, proof::Proof, random, steps};
use anyrig_caps::Room;
use anyrig_provider_contract::{Keys, Machine, Order, OwnEnd};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::{Body, Record, Reservation},
    server::ServerState,
    words::span,
};

use crate::{
    Lifecycle, PAUSE, Progress, Request, Stop, key, not_a_server,
    own_end::Made,
    request::{most, within},
    server_mut,
    stop::nothing_started,
};

/// How often a server is looked for after the answer to its start was lost.
const SEARCHES: u32 = 6;

/// A server that answers ssh and has proved that it ends by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    pub record: Record,
    /// It was there already, from an earlier request with the same key. No new money was taken.
    pub is_reused: bool,
    /// The most it can cost until its end. Nothing when the record of that is missing.
    pub most: Option<Usd>,
    /// What is left of each cap that covers it. Empty for a reused one, because it took nothing.
    pub rooms: Vec<Room>,
}

impl Lifecycle<'_> {
    /// Starts a server and returns its record once ssh works on it and it has proved that it ends by itself. A
    /// server that does not do both is ended again. A request whose key has a server already gets that one.
    pub async fn start(&self, request: &Request) -> Result<Started, Refusal> {
        self.start_until(request, &Stop::default()).await
    }

    /// The same, until somebody asks it to stop. What was started by then is ended before this returns.
    pub async fn start_until(&self, request: &Request, stop: &Stop) -> Result<Started, Refusal> {
        let began = Instant::now();
        self.check_block(&request.profile).await?;
        loop {
            let (price, own_price) = self.price(request).await?;
            let account_id = self.provider.account_id().await?;
            let record = self.plan(request, account_id, price, own_price)?;
            let path = self.home.lock(record.id.as_str());
            let lock = self.lock(record.id.as_str())?;
            let first = if stop.is_asked() {
                Err(nothing_started())
            } else {
                match self.reserve(&record, request.max_usd) {
                    Ok(Reserved::New(rooms)) => {
                        stop.is_for(&record.id);
                        let record = self.run(record, stop).await?;
                        return Ok(Started {
                            most: most(&record).ok(),
                            record,
                            is_reused: false,
                            rooms,
                        });
                    }
                    Ok(Reserved::Before(first)) => Ok(first),
                    Err(why) => Err(why),
                }
            };
            drop(lock);
            // Nothing was written, so nobody has ever seen this ID and nobody else can hold its lock. A
            // program that asks again and again while there is no room would leave a file each time.
            files::remove(&path)?;
            let first = first?;
            let left = self.patience.saturating_sub(began.elapsed());
            let known = tokio::select! {
                known = self.first_server(&first, left) => known?,
                // The first server is another request's, so it stays.
                () = stop.comes() => return Err(nothing_started()),
            };
            if let Some(record) = known {
                return Ok(Started {
                    most: self.reserved(&record)?,
                    record,
                    is_reused: true,
                    rooms: Vec::new(),
                });
            }
        }
    }

    /// Everything after the money is set aside.
    async fn run(&self, mut record: Record, stop: &Stop) -> Result<Record, Refusal> {
        steps::reached("start.recorded");
        let written = Proof::before(&record, self.clock.now())
            .ok_or_else(|| not_a_server(&record.id))
            .and_then(|proof| proof.write(self.home).map(|()| proof));
        let mut proof = match written {
            Ok(proof) => proof,
            Err(why) => {
                // The provider was not asked, so nothing can run.
                self.close_unasked(&mut record).await?;
                return Err(why);
            }
        };
        steps::reached("start.proof-written");
        let keys = if self.is_linked() {
            // Nobody logs in there, so there is no key, and none that somebody could steal.
            Ok(None)
        } else {
            self.access(&record.id).make_keys().await.map(Some)
        };
        let keys = match keys {
            Ok(keys) => keys,
            Err(why) => {
                self.close_unasked(&mut record).await?;
                return Err(why);
            }
        };
        steps::reached("start.keys-made");
        if stop.is_asked() {
            self.close_unasked(&mut record).await?;
            return Err(nothing_started());
        }

        let machine = self.ask(&mut record, &proof, keys).await?;
        steps::reached("start.asked");
        self.claim(&mut proof, &machine)?;
        steps::reached("start.id-written");
        self.adopt(&mut record, &machine)?;
        steps::reached("start.pending");
        if stop.is_asked() {
            return Err(self.end_stopped(&mut record).await);
        }

        (self.progress)(Progress::Made);
        if let Err(why) = self.reach(&record, &machine.id, stop).await {
            return Err(if stop.is_asked() {
                self.end_stopped(&mut record).await
            } else {
                self.end_unproved(&mut record, why.cause, why).await
            });
        }
        steps::reached("start.answered");
        (self.progress)(Progress::Answered);
        if let Err(why) = self.prove(&mut record, &machine).await {
            return Err(self
                .end_unproved(&mut record, Cause::EndNotProved, why)
                .await);
        }
        steps::reached("start.proved");
        if stop.is_asked() {
            return Err(self.end_stopped(&mut record).await);
        }
        Ok(record)
    }

    /// Sets the money for the whole time aside, before the provider is asked. The caps are asked in the same
    /// change that writes it down, so another start sees either both or none. The same holds for the
    /// request key: when it has a server already, this returns that server and writes nothing. That comes
    /// before every limit, because a repeat starts nothing and takes no money.
    fn reserve(&self, record: &Record, max_usd: Option<Usd>) -> Result<Reserved, Refusal> {
        let amount = most(record)?;
        let reservation = Record {
            id: random::record_id(record.created_at)?,
            body: Body::Reservation(Reservation {
                server: record.id.clone(),
                amount,
                spent: None,
            }),
            ..record.clone()
        };
        self.store.write(|write| {
            let records = write.list(false)?;
            if let Some(first) = key::holder(&records, record) {
                key::same_request(first, record)?;
                return Ok(Reserved::Before(first.id.clone()));
            }
            self.check_limits(&records, record)?;
            within(record, max_usd)?;
            let rooms = self.room(self.home.proofs()?, &records, record, |_| Ok(amount))?;
            write.put(record)?;
            write.put(&reservation)?;
            Ok(Reserved::New(rooms))
        })
    }

    /// Asks the provider for the server. When the answer is lost, it looks for the server by its tag.
    async fn ask(
        &self,
        record: &mut Record,
        proof: &Proof,
        keys: Option<Keys>,
    ) -> Result<Machine, Refusal> {
        let (tag, project) = (record.id.clone(), record.project.clone());
        let server = server_mut(record)?;
        let order = Order {
            tag: tag.clone(),
            name: format!("anyrig-{tag}"),
            project,
            server_type: server.server_type.clone(),
            region: server.region.clone(),
            capacity: server.capacity,
            end: server.reserved_end,
            boot: keys.as_ref().map_or_else(String::new, |keys| {
                anyrig_access::boot(
                    &tag,
                    keys,
                    (self.provider.abilities().own_end == OwnEnd::ByTimerInside)
                        .then_some(server.reserved_end),
                )
            }),
            keys: keys.unwrap_or_else(|| Keys {
                login: String::new(),
                host: String::new(),
            }),
            wishes: anyrig_provider_contract::Wishes::default(),
        };
        let failure = match self.provider.start(&order).await {
            Ok(machine) => return Ok(machine),
            Err(failure) => failure,
        };
        if !failure.may_have_happened() {
            // Nothing runs now, and still something can have run until the provider ended it again.
            let spent = failure.spent.unwrap_or(Usd::ZERO);
            self.close(record, self.clock.now(), Some(spent)).await?;
            return Err(failure.into());
        }
        for _ in 0..SEARCHES {
            // More than one match means that somebody copied the tag, and then none of them is certain.
            if let Ok(found) = self.provider.find(&tag, &order.region).await
                && let [machine] = found.as_slice()
                && self.fits(proof, machine)
            {
                return Ok(machine.clone());
            }
            self.clock.sleep(PAUSE).await;
        }
        Err(Refusal::new(
            Cause::CannotTell,
            format!("The provider did not say whether server {tag} started: {failure}"),
            "Its money stays reserved. anyrig looks for it again on its next run",
        ))
    }

    /// Writes down which server it is, before anything else is done with it.
    fn adopt(&self, record: &mut Record, machine: &Machine) -> Result<(), Refusal> {
        // Where the provider says no time, the record's own is the earlier one, so the cost is never too low.
        let started_at = machine.started_at.unwrap_or(record.created_at);
        self.keep(record, |server| {
            server.state = ServerState::Pending;
            server.provider_id = Some(machine.id.clone());
            server.parts.clone_from(&machine.parts);
            server.started_at = Some(started_at);
        })
    }

    /// Reads the server's own end back. Only an end that is no later than the money reaches counts.
    async fn prove(&self, record: &mut Record, machine: &Machine) -> Result<(), Refusal> {
        let proved = self
            .own_end(Made {
                id: &record.id,
                provider_id: &machine.id,
                parts: &machine.parts,
            })
            .await?;
        let reserved = server_mut(record)?.reserved_end;
        let Some(end) = proved.filter(|end| *end <= reserved) else {
            let found = proved.map_or_else(
                || "it has no end of its own".to_owned(),
                |end| {
                    format!(
                        "its own end comes {} later",
                        span(end.duration_since(reserved))
                    )
                },
            );
            return Err(Refusal::new(
                Cause::EndNotProved,
                format!("The server does not end by itself when it should: {found}"),
                "Try again. If it stays, report it",
            ));
        };
        if self.is_linked() {
            self.mark_over_link(record, machine).await?;
        }
        self.provider.mark_proved(&machine.id).await?;
        steps::reached("start.marked");
        self.keep(record, |server| {
            server.state = ServerState::Proved;
            server.proved_end = Some(end);
        })
    }

    /// Closes the record of a server that does not exist.
    async fn close_unasked(&self, record: &mut Record) -> Result<(), Refusal> {
        self.close(record, self.clock.now(), Some(Usd::ZERO)).await
    }

    /// Ends a server that cannot be used, for this cause, and says so whatever the end itself brings.
    async fn end_unproved(&self, record: &mut Record, cause: Cause, why: Refusal) -> Refusal {
        match self.finish(record).await {
            Ok(_) => Refusal::new(
                cause,
                format!("{}. The server was ended", why.message),
                why.fix,
            ),
            Err(end) => Refusal::new(
                Cause::CannotTell,
                format!(
                    "{}. Ending the server failed too: {}",
                    why.message, end.message
                ),
                format!("End it now: anyrig down {}. {}", record.id, end.fix),
            ),
        }
    }

    /// Ends a server whose start was told to stop, and says what is left.
    async fn end_stopped(&self, record: &mut Record) -> Refusal {
        let id = record.id.clone();
        match self.finish(record).await {
            Ok(_) => Refusal::new(
                Cause::Stopped,
                format!("It was told to stop. Server {id} was ended, and nothing of it is left"),
                "Ask again when you need the server",
            ),
            Err(why) => Refusal::new(
                Cause::CannotTell,
                format!(
                    "It was told to stop, and server {id} may still run and cost money: {}",
                    why.message
                ),
                format!("End it now: anyrig down {id}. {}", why.fix),
            ),
        }
    }
}

/// What came of setting money aside.
enum Reserved {
    /// It is done, and this is left of the caps.
    New(Vec<Room>),
    /// The request key has this server already.
    Before(RecordId),
}
