//! What is asked for, what it costs, and what a start would do with it.

use std::collections::BTreeMap;

use anyrig_base::random;
use anyrig_caps::{Room, cost_with};
use anyrig_provider_contract::Offer;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    record::{Body, RECORD_VERSION, Record},
    server::{Account, Beside, Capacity, RequestKey, Server, ServerState},
};
use jiff::SignedDuration;

use crate::{Lifecycle, key, not_a_server, reservation_mut, reservation_of};

/// The shortest time a server is rented for. Its start costs minutes in which it does no work, and it counts
/// as an hour against the caps in any case, so work that follows should find it still there.
pub const SHORTEST: SignedDuration = SignedDuration::from_hours(1);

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
    /// At least [`SHORTEST`].
    pub time: SignedDuration,
    /// How much it sends to the internet, when somebody said it. Its price is set aside too, where the provider
    /// names one.
    pub traffic_out_gib: Option<u64>,
    /// Refuse when the server could cost more than this until its end.
    pub max_usd: Option<Usd>,
    /// Asking again with the same key gives the same server back.
    pub key: Option<String>,
}

/// What a start would do, before anybody agrees to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    /// What would be written down. Its ID is made up, unless `is_reused`: then it is the server that has the
    /// request's key already.
    pub record: Record,
    pub is_reused: bool,
    /// The most it can cost until its end. Nothing when the record of that is missing.
    pub most: Option<Usd>,
    /// What would be left of each cap that covers it. Empty when nothing new would start.
    pub rooms: Vec<Room>,
    /// What the provider says of it now. Nothing when nothing new would start.
    pub offer: Option<Offer>,
}

impl Lifecycle<'_> {
    /// Says what a start would do and refuses what a start would refuse. It writes nothing, and asks the
    /// provider only for its prices. All of it can be different a moment later, so the start asks again.
    pub async fn quote(&self, request: &Request) -> Result<Quote, Refusal> {
        let offer = self.offer(request).await?;
        let proofs = self.home.proofs()?;
        let records = self.store.list(false)?;
        // Which account the login opens is for the start to find out.
        let mut record = self.plan(request, String::new(), &offer)?;
        if let Some(first) = key::holder(&records, &record) {
            record
                .account
                .account_id
                .clone_from(&first.account.account_id);
            key::same_request(first, &record)?;
            let first = first.clone();
            let mut reservation = reservation_of(records.sound, &first.id);
            let most = reservation.as_mut().and_then(reservation_mut);
            let most = most.map(|its| its.amount);
            return Ok(Quote {
                record: first,
                is_reused: true,
                most,
                rooms: Vec::new(),
                offer: None,
            });
        }
        let most = within(&record, request.max_usd)?;
        let rooms = self.room(proofs, &records, &record, |_| Ok(most))?;
        Ok(Quote {
            record,
            is_reused: false,
            most: Some(most),
            rooms,
            offer: Some(offer),
        })
    }

    /// What the provider offers for what is asked for, with its price. Refuses a request that no server fits.
    pub(crate) async fn offer(&self, request: &Request) -> Result<Offer, Refusal> {
        if let Some(key) = &request.key {
            key::check(key)?;
        }
        if request.time < SHORTEST {
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "A server is rented for an hour at least, and this asks for {:#}",
                    request.time
                ),
                "Ask for an hour or more. A server can be ended sooner at any time",
            ));
        }
        if !self.provider.abilities().starts_and_ends {
            return Err(Refusal::new(
                Cause::Unsupported,
                format!("{} has no servers to start", self.provider.name()),
                "Name an account of a provider that rents servers",
            ));
        }
        if !self.provider.abilities().takes_keys {
            return Err(Refusal::new(
                Cause::Unsupported,
                format!(
                    "{} cannot give a server its keys with the start, so nobody could tell it from another one",
                    self.provider.name()
                ),
                "Name an account of another provider",
            ));
        }
        anyrig_access::check_tools()?;
        let offers = self.provider.offers(&request.region).await?;
        offers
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
            })
    }

    /// The record of what will be asked for.
    pub(crate) fn plan(
        &self,
        request: &Request,
        account_id: String,
        offer: &Offer,
    ) -> Result<Record, Refusal> {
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
                beside: beside(offer, request),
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
}

/// What this offer costs beside its hours, for what is asked for. An amount that is too large to count becomes the
/// largest there is, so that no cap lets it through.
fn beside(offer: &Offer, request: &Request) -> Beside {
    let traffic = offer.more.traffic_out_per_gib.zip(request.traffic_out_gib);
    Beside {
        least: offer.more.least,
        traffic: traffic.map(|(each, gib)| Usd::from_micros(each.micros().saturating_mul(gib))),
    }
}

/// The most that a server costs until the end that money is set aside for.
pub(crate) fn most(record: &Record) -> Result<Usd, Refusal> {
    let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
    cost_with(server, record.created_at, server.reserved_end)
}

/// The same, once it is known to pass no limit that came with the request.
pub(crate) fn within(record: &Record, max_usd: Option<Usd>) -> Result<Usd, Refusal> {
    let most = most(record)?;
    match max_usd.filter(|max| most > *max) {
        None => Ok(most),
        Some(max) => Err(Refusal::new(
            Cause::CapReached,
            format!("It could cost {most} until its end, and the limit is {max}"),
            "Ask for a shorter time or a cheaper type, or raise the limit",
        )),
    }
}
