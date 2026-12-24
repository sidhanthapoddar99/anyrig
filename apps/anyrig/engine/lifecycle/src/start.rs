//! Starting a server.

use std::{collections::BTreeMap, time::Instant};

use anyrig_base::{files, random, steps};
use anyrig_caps::cost_of;
use anyrig_provider_contract::{Machine, Order};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::{Body, RECORD_VERSION, Record, Reservation},
    server::{Account, Capacity, RequestKey, Server, ServerState},
};
use jiff::SignedDuration;

use crate::{Lifecycle, PAUSE, key, proof::Proof, server_mut};

/// How often a server is looked for after the answer to its start was lost.
const SEARCHES: u32 = 6;

/// What a person or a program asks for.
#[derive(Clone, Debug)]
pub struct Request {
    pub name: String,
    pub description: String,
    pub project: Option<String>,
    pub labels: BTreeMap<String, String>,
    pub profile: String,
    pub server_type: String,
    pub region: String,
    pub capacity: Capacity,
    pub time: SignedDuration,
    /// Refuse when the server could cost more than this until its end.
    pub max_usd: Option<Usd>,
    /// Asking again with the same key gives the same server back.
    pub key: Option<String>,
}

/// A server that runs and has proved that it ends by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    pub record: Record,
    /// It was there already, from an earlier request with the same key. No new money was taken.
    pub is_reused: bool,
}

impl Lifecycle<'_> {
    /// Starts a server and returns its record once the server has proved that it ends by itself. A server
    /// that cannot prove it is ended again. A request whose key has a server already gets that one.
    pub async fn start(&self, request: &Request) -> Result<Started, Refusal> {
        if let Some(key) = &request.key {
            key::check(key)?;
        }
        let began = Instant::now();
        loop {
            let record = self.plan(request).await?;
            let path = self.home.lock(record.id.as_str());
            let lock = self.lock(record.id.as_str())?;
            let first = match self.reserve(&record, request.max_usd) {
                Ok(None) => {
                    let record = self.run(record).await?;
                    return Ok(Started {
                        record,
                        is_reused: false,
                    });
                }
                Ok(Some(first)) => Ok(first),
                Err(why) => Err(why),
            };
            drop(lock);
            // Nothing was written, so nobody has ever seen this ID and nobody else can hold its lock. A
            // program that asks again and again while there is no room would leave a file each time.
            files::remove(&path)?;
            let first = first?;
            let left = self.patience.saturating_sub(began.elapsed());
            if let Some(record) = self.first_server(&first, left).await? {
                return Ok(Started {
                    record,
                    is_reused: true,
                });
            }
        }
    }

    /// Everything after the money is set aside.
    async fn run(&self, mut record: Record) -> Result<Record, Refusal> {
        steps::reached("start.recorded");
        let written = Proof::before(&record, self.clock.now())
            .and_then(|proof| self.write_proof(&proof).map(|()| proof));
        let mut proof = match written {
            Ok(proof) => proof,
            Err(why) => {
                // The provider was not asked, so nothing can run.
                self.close(&mut record, self.clock.now(), Some(Usd::ZERO))?;
                return Err(why);
            }
        };
        steps::reached("start.proof-written");

        let machine = self.ask(&mut record, &proof).await?;
        steps::reached("start.asked");
        self.claim(&mut proof, &machine)?;
        steps::reached("start.id-written");
        self.adopt(&mut record, &machine)?;
        steps::reached("start.pending");

        if let Err(why) = self.prove(&mut record, &machine).await {
            return Err(self.end_unproved(&mut record, why).await);
        }
        steps::reached("start.proved");
        Ok(record)
    }

    /// The record of what will be asked for, with the price that the provider says.
    async fn plan(&self, request: &Request) -> Result<Record, Refusal> {
        if !self.provider.abilities().starts_and_ends {
            return Err(Refusal::new(
                Cause::Unsupported,
                format!("{} has no servers to start", self.provider.name()),
                "Name an account of a provider that rents servers",
            ));
        }
        let account_id = self.provider.account_id().await?;
        let offers = self.provider.offers(&request.region).await?;
        let offer = offers
            .into_iter()
            .find(|offer| {
                offer.server_type == request.server_type && offer.capacity == request.capacity
            })
            .ok_or_else(|| {
                Refusal::new(
                    Cause::WrongRegion,
                    format!(
                        "{} is not offered in {}",
                        request.server_type, request.region
                    ),
                    "Choose another region or type",
                )
            })?;
        let now = self.clock.now();
        let end = now
            .checked_add(request.time)
            .map_err(|_| Refusal::new(Cause::Usage, "That time is too long", "Give fewer hours"))?;
        Ok(Record {
            version: RECORD_VERSION,
            id: random::record_id(now)?,
            owner: self.node.clone(),
            requester: self.node.clone(),
            name: request.name.clone(),
            description: request.description.clone(),
            project: request.project.clone(),
            account: Account {
                provider: self.provider.name().to_owned(),
                profile: request.profile.clone(),
                account_id,
            },
            labels: request.labels.clone(),
            created_at: now,
            changed_at: now,
            body: Body::Server(Server {
                state: ServerState::Wanted,
                provider_id: None,
                parts: Vec::new(),
                region: request.region.clone(),
                server_type: request.server_type.clone(),
                capacity: request.capacity,
                price_per_hour: offer.price_per_hour,
                reserved_end: end,
                proved_end: None,
                started_at: None,
                gone_at: None,
                request: request.key.clone().map(|key| RequestKey {
                    key,
                    time: request.time,
                }),
            }),
        })
    }

    /// Sets the money for the whole time aside, before the provider is asked. The caps are asked in the same
    /// change that writes it down, so another start sees either both or none. The same holds for the
    /// request key: when it has a server already, this returns that server and writes nothing. That comes
    /// before every limit, because a repeat starts nothing and takes no money.
    fn reserve(&self, record: &Record, max_usd: Option<Usd>) -> Result<Option<RecordId>, Refusal> {
        let server = record
            .server()
            .ok_or_else(|| crate::not_a_server(&record.id))?;
        let amount = cost_of(
            server.price_per_hour,
            record.created_at,
            server.reserved_end,
        )?;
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
                return Ok(Some(first.id.clone()));
            }
            if let Some(max) = max_usd.filter(|max| amount > *max) {
                return Err(Refusal::new(
                    Cause::CapReached,
                    format!("It could cost {amount} until its end, and the limit is {max}"),
                    "Ask for a shorter time or a cheaper type, or raise the limit",
                ));
            }
            let book = self.book(&records)?;
            book.check_end(server.reserved_end)?;
            book.check(&record.account, amount)?;
            write.put(record)?;
            write.put(&reservation)?;
            Ok(None)
        })
    }

    /// Asks the provider for the server. When the answer is lost, it looks for the server by its tag.
    async fn ask(&self, record: &mut Record, proof: &Proof) -> Result<Machine, Refusal> {
        let tag = record.id.clone();
        let server = server_mut(record)?;
        let order = Order {
            tag: tag.clone(),
            name: format!("anyrig-{tag}"),
            server_type: server.server_type.clone(),
            region: server.region.clone(),
            capacity: server.capacity,
            end: server.reserved_end,
        };
        let failure = match self.provider.start(&order).await {
            Ok(machine) => return Ok(machine),
            Err(failure) => failure,
        };
        if !failure.may_have_happened() {
            self.close(record, self.clock.now(), Some(Usd::ZERO))?;
            return Err(failure.into());
        }
        for _ in 0..SEARCHES {
            // More than one match means that somebody copied the tag, and then none of them is certain.
            if let Ok(found) = self.provider.find(&tag).await
                && let [machine] = found.as_slice()
                && proof.fits(machine)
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
        self.keep(record, |server| {
            server.state = ServerState::Pending;
            server.provider_id = Some(machine.id.clone());
            server.parts.clone_from(&machine.parts);
            server.started_at = Some(machine.started_at);
        })
    }

    /// Reads the server's own end back. Only an end that is no later than the money reaches counts.
    async fn prove(&self, record: &mut Record, machine: &Machine) -> Result<(), Refusal> {
        let proved = self.provider.prove_end(&machine.id).await?;
        let reserved = server_mut(record)?.reserved_end;
        let Some(end) = proved.filter(|end| *end <= reserved) else {
            let found = proved.map_or_else(|| "none".to_owned(), |end| end.to_string());
            return Err(Refusal::new(
                Cause::EndNotProved,
                format!(
                    "The server should end by itself at {reserved}, and its own end is {found}"
                ),
                "Try again. If it stays, report it",
            ));
        };
        self.provider.mark_proved(&machine.id).await?;
        steps::reached("start.marked");
        self.keep(record, |server| {
            server.state = ServerState::Proved;
            server.proved_end = Some(end);
        })
    }

    /// Ends a server that gave no proof, and says so whatever the end itself brings.
    async fn end_unproved(&self, record: &mut Record, why: Refusal) -> Refusal {
        match self.finish(record).await {
            Ok(()) => Refusal::new(
                Cause::EndNotProved,
                format!("{}. The server was ended", why.message),
                why.fix,
            ),
            Err(end) => Refusal::new(
                Cause::CannotTell,
                format!(
                    "{}. Ending the server failed too: {}",
                    why.message, end.message
                ),
                format!(
                    "End it now: server {} at {}. {}",
                    record.id, record.account.provider, end.fix
                ),
            ),
        }
    }
}
