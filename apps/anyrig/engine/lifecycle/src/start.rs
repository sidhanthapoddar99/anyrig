//! Starting a server.

use anyrig_base::{proof::Proof, steps};
use anyrig_caps::Room;
use anyrig_provider_contract::{Keys, Machine, Order, Wishes};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    server::ServerState,
    words::span,
};

use crate::{
    Lifecycle, PAUSE, Progress, Request, Stop, not_a_server,
    own_end::Made,
    server_mut,
    stop::{Halt, nothing_started},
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
        let mut all = self.start_group(request, None, stop).await?;
        let record = all.servers.pop();
        Ok(Started {
            record: record.ok_or_else(|| Refusal::internal("A start gave no server"))?,
            is_reused: all.is_reused,
            most: all.most,
            rooms: all.rooms,
        })
    }

    /// Everything after the money is set aside.
    pub(crate) async fn run(&self, mut record: Record, stop: &Halt<'_>) -> Result<Record, Refusal> {
        steps::reached("start.recorded");
        let (mut proof, keys) = match self.proof_and_keys(&record).await {
            Ok(both) => both,
            Err(why) => {
                // The provider was not asked, so nothing can run.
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

        if let Err(why) = not_dearer(&mut record, &machine) {
            return Err(self.end_unproved(&mut record, why.cause, why).await);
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
        self.watch_for_notice(&mut record).await;
        if stop.is_asked() {
            return Err(self.end_stopped(&mut record).await);
        }
        Ok(record)
    }

    /// What has to lie on this computer before the provider is asked for the server.
    async fn proof_and_keys(&self, record: &Record) -> Result<(Proof, Option<Keys>), Refusal> {
        let proof = Proof::before(record, self.clock.now());
        let proof = proof.ok_or_else(|| not_a_server(&record.id))?;
        proof.write(self.home)?;
        steps::reached("start.proof-written");
        Ok((proof, self.keys(&record.id).await?))
    }

    /// The keys of a new server. Without ssh nobody logs in there, so there is none, and none that somebody could steal.
    async fn keys(&self, id: &RecordId) -> Result<Option<Keys>, Refusal> {
        if self.is_linked() {
            return Ok(None);
        }
        self.access(id).make_keys().await.map(Some)
    }

    /// Asks the provider for the server. When the answer is lost, it looks for the server by its tag.
    async fn ask(
        &self,
        record: &mut Record,
        proof: &Proof,
        keys: Option<Keys>,
    ) -> Result<Machine, Refusal> {
        let from = match self.source(record) {
            Ok(from) => from,
            Err(why) => {
                self.close_unasked(record).await?;
                return Err(why);
            }
        };
        let (tag, project) = (record.id.clone(), record.project.clone());
        let end = server_mut(record)?.reserved_end;
        let boot = match self.boot_text(&tag, keys.as_ref(), end, from.is_some()) {
            Ok(boot) => boot,
            Err(why) => {
                self.close_unasked(record).await?;
                return Err(why);
            }
        };
        let server = server_mut(record)?;
        let order = Order {
            tag: tag.clone(),
            name: format!("anyrig-{tag}"),
            project,
            server_type: server.server_type.clone(),
            region: server.region.clone(),
            capacity: server.capacity,
            end: server.reserved_end,
            boot,
            keys: keys.unwrap_or_else(|| Keys {
                login: String::new(),
                host: String::new(),
            }),
            wishes: Wishes {
                // The money for the whole time is set aside at this price, so nothing dearer may start. Where the
                // account pays in units the dollars go by a rate that the provider may not know, and what was
                // agreed to are the units of this type.
                most_per_hour: server.own_price.is_none().then_some(server.price_per_hour),
                disk_gib: from.as_ref().and_then(|from| from.disk_gib),
                is_watched: self.home.service_runs(),
                image: from.map(|from| from.id),
                ..Wishes::default()
            },
        };
        let failure = match self.provider.start(&order).await {
            Ok(machine) => return Ok(machine),
            Err(failure) => failure,
        };
        if !failure.may_have_happened() {
            if failure.has_run {
                self.close_taken_back(record).await?;
            } else {
                self.close_unasked(record).await?;
            }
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
        let price = server_mut(record)?.price_per_hour;
        let proved = self
            .own_end(Made {
                id: &record.id,
                provider_id: &machine.id,
                parts: &machine.parts,
                price,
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

    /// Closes the record of a server that ran and that its provider took back during the start. Nobody said when
    /// it began to bill, so it counts from the moment it was asked for.
    async fn close_taken_back(&self, record: &mut Record) -> Result<(), Refusal> {
        let asked_at = record.created_at;
        server_mut(record)?.started_at = Some(asked_at);
        self.close(record, self.clock.now(), None).await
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

/// Refuses a server for which the provider took more than the money that was set aside for it. It counts most
/// for one that was found again after a lost answer, because then nobody has compared the two. A price that is not
/// known yet is compared before the end is proved, with [`anyrig_provider_contract::Provider::lasts_until`].
fn not_dearer(record: &mut Record, machine: &Machine) -> Result<(), Refusal> {
    let agreed = server_mut(record)?.price_per_hour;
    match machine.price_per_hour.filter(|price| *price > agreed) {
        None => Ok(()),
        Some(price) => Err(Refusal::new(
            Cause::CapReached,
            format!("The server costs {price} an hour, and {agreed} was agreed to"),
            "Look at the prices again, then try again",
        )),
    }
}
