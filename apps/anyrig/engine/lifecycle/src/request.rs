//! What is asked for, what it costs, and what a start would do with it.

use std::collections::BTreeMap;

use anyrig_base::random;
use anyrig_caps::{Room, cost_with};
use anyrig_provider_contract::{More, Offer};
use anyrig_store::Shared;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::{Body, RECORD_VERSION, Record},
    server::{
        Account, Beside, Capacity, Group, RequestKey, SavesCost, Sends, Server, ServerState, Taking,
    },
    specs::Specs,
    words::count,
};
use jiff::SignedDuration;

use crate::{
    Lifecycle, key, not_a_server,
    offers::{offers_of, own_price},
};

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
    /// How much each of the servers sends to the internet, when somebody said it. Its price is set aside too, where the
    /// provider names one.
    pub traffic_out_gib: Option<u64>,
    /// What the saves of its job can send to their buckets until its end. It is counted beside the reservation, because
    /// each look at the job lowers it.
    pub sends: Option<JobSends>,
    /// Refuse when the server could cost more than this until its end.
    pub max_usd: Option<Usd>,
    /// Asking again with the same key gives the same server back.
    pub key: Option<String>,
    /// The job that ends it once its work is done.
    pub job: Option<RecordId>,
    /// The account has no room for more than this at the provider. It counts like a cap that is reached.
    pub room: Option<Full>,
    /// The image or snapshot of this computer that it starts from. Without one it is the provider's plain system.
    pub from: Option<RecordId>,
    /// The limit in dollars that it shares with others, such as the other servers of a fleet. It is asked in the same
    /// change that sets the money aside, like every cap.
    pub shared: Option<Shared>,
    /// Refuse when an hour of one server costs more than this.
    pub most_per_hour: Option<Usd>,
    /// The place in a group that started before, for a server that comes later. It is one server then, without a size.
    pub place: Option<Group>,
}

/// The job that a server is started for, and what it can send from there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobSends {
    pub job: RecordId,
    pub to: Vec<Sends>,
}

/// A limit of the provider's own that has room for so many servers, and no more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Full {
    pub servers: usize,
    /// Why there is no room for one more.
    pub why: Refusal,
}

/// How many servers of one kind to start together. The name in the [`Request`] is then the group's, and its key
/// and the most it may cost count for all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub count: u32,
    /// Start none when there is room for fewer than this, and end all when fewer come up. Said in advance,
    /// because nobody may be there to ask when some of them fail.
    pub at_least: u32,
}

impl Size {
    /// The most that start together. Each one is a login over ssh from this computer at the same moment.
    pub const MOST: u32 = 50;

    pub fn check(self) -> Result<(), Refusal> {
        let (is_wrong, fix) = if self.count == 0 || self.count > Self::MOST {
            (
                format!("{} servers cannot start together", self.count),
                format!("Ask for 1 to {}", Self::MOST),
            )
        } else if self.at_least == 0 || self.at_least > self.count {
            (
                format!(
                    "At least {} of {} servers makes no sense",
                    self.at_least, self.count
                ),
                format!("Give a number from 1 to {}", self.count),
            )
        } else {
            return Ok(());
        };
        Err(Refusal::new(Cause::Usage, is_wrong, fix))
    }
}

/// How many servers are asked for.
fn servers_of(size: Option<Size>) -> u32 {
    size.map_or(1, |size| size.count)
}

/// The fewest servers that will do.
pub(crate) fn at_least(size: Option<Size>) -> usize {
    size.map_or(1, |size| size.at_least as usize)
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
}

impl Lifecycle<'_> {
    /// Says what a start would do and refuses what a start would refuse. It writes nothing, and asks the
    /// provider only for its prices. All of it can be different a moment later, so the start asks again.
    pub async fn quote(&self, request: &Request) -> Result<Quote, Refusal> {
        let mut all = self.quote_group(request, None).await?;
        Ok(Quote {
            record: all.servers.pop().ok_or_else(no_server)?,
            is_reused: all.is_reused,
            most: all.most,
            rooms: all.rooms,
        })
    }

    /// What the provider offers for what is asked for. Refuses a request that no server fits, and an end that the
    /// provider cannot hold.
    pub(crate) async fn offer(
        &self,
        request: &Request,
        size: Option<Size>,
    ) -> Result<Offer, Refusal> {
        if let Some(key) = &request.key {
            key::check(key)?;
        }
        size.map_or(Ok(()), Size::check)?;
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
        // Without a key the provider itself has to vouch for which server is which.
        if !self.provider.abilities().takes_keys && !self.is_linked() {
            return Err(Refusal::new(
                Cause::Unsupported,
                format!(
                    "{} cannot give a server its keys with the start, so nobody could tell it from another one",
                    self.provider.name()
                ),
                "Name an account of another provider",
            ));
        }
        self.has_room_for(servers_of(size))?;
        self.is_watched_enough(request.capacity)?;
        self.first_end(self.clock.now(), request.time)?;
        if !self.is_linked() {
            anyrig_access::check_tools()?;
        }
        let offers = offers_of(
            self.provider,
            &request.region,
            &request.server_type,
            self.disk_for(request)?,
            self.config,
        )
        .await?;
        // The plan of the account can be known only now, and with it how long a server may run.
        self.first_end(self.clock.now(), request.time)?;
        let offer = offers.into_iter().find(|offer| {
            offer.server_type == request.server_type && offer.capacity == request.capacity
        });
        let Some(offer) = offer.map_or_else(|| self.taken_before(request), |it| Ok(Some(it)))?
        else {
            return Err(Refusal::new(
                Cause::WrongRegion,
                format!(
                    "{} is not offered in {}",
                    request.server_type, request.region
                ),
                "Choose another region or type",
            ));
        };
        if let Some(most) = request
            .most_per_hour
            .filter(|most| offer.price_per_hour > *most)
        {
            return Err(Refusal::new(
                Cause::CapReached,
                format!(
                    "{} costs {} an hour now, and the most for one is {most}",
                    offer.server_type, offer.price_per_hour
                ),
                "Wait until it is cheaper, or agree to a higher price",
            ));
        }
        let servers = servers_of(size);
        match offer.more.most_servers.filter(|most| servers > *most) {
            None => Ok(offer),
            Some(most) => Err(Refusal::new(
                Cause::NoCapacity,
                format!(
                    "{} is one certain machine, so no more than {} can come of it, and this asks for {servers}",
                    offer.server_type,
                    count(most as usize, "server")
                ),
                "Start each server by itself, and choose another type for each. See them: anyrig types",
            )),
        }
    }

    /// The offer that a request with this key took before. Where a type is one certain machine it is gone from the
    /// list since then, and the program that asks again still has to get its server.
    fn taken_before(&self, request: &Request) -> Result<Option<Offer>, Refusal> {
        let Some(key) = &request.key else {
            return Ok(None);
        };
        let records = self.store.list(true)?;
        let first = key::holders(&records, self.node, key);
        let server = first.first().and_then(|record| record.server());
        Ok(server.map(|server| Offer {
            server_type: request.server_type.clone(),
            region: request.region.clone(),
            capacity: request.capacity,
            price_per_hour: server.price_per_hour,
            specs: Specs::default(),
            as_of: self.clock.now(),
            more: More::default(),
        }))
    }

    /// The records of what will be asked for, first to last.
    pub(crate) fn plan(
        &self,
        request: &Request,
        size: Option<Size>,
        account_id: &str,
        offer: &Offer,
    ) -> Result<Vec<Record>, Refusal> {
        let now = self.clock.now();
        // One moment counts for all of them, or their steps would not count from the same one.
        let end = self.first_end(now, request.time)?;
        let own_price = own_price(offer)?.map(Box::new);
        let is_spot = request.capacity == Capacity::Spot;
        let ids = (0..servers_of(size)).map(|_| random::record_id(now));
        let mut ids: Vec<_> = ids.collect::<Result<_, _>>()?;
        // Every list of records goes by their IDs, and there the first of a group should stand first too.
        ids.sort();
        let first = ids.first().cloned().ok_or_else(no_server)?;
        let place = |number| {
            let later = request.place.clone();
            later.or_else(|| {
                size.map(|size| Group {
                    id: first.clone(),
                    name: request.name.clone(),
                    number,
                    asked: size.count,
                })
            })
        };
        let mut labels = request.labels.clone();
        if let Some(group) = place(1) {
            let its = labels.entry(Group::LABEL.to_owned());
            its.or_insert(group.name);
        }
        let one = |(number, id): (u32, RecordId)| Record {
            version: RECORD_VERSION,
            id,
            owner: self.node.clone(),
            requester: self.node.clone(),
            name: match place(number) {
                Some(group) => format!("{}-{}", group.name, group.number),
                None => request.name.clone(),
            },
            description: request.description.clone(),
            project: request.project.clone(),
            account: Account {
                provider: self.provider.name().to_owned(),
                profile: request.profile.clone(),
                account_id: account_id.to_owned(),
            },
            labels: labels.clone(),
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
                own_price: own_price.clone(),
                after_end_per_hour: offer.more.after_end_per_hour,
                beside: beside(offer, request, self.provider.name()),
                reserved_end: end,
                proved_end: None,
                started_at: None,
                gone_at: None,
                is_end_unknown: false,
                is_linked: self.is_linked(),
                not_running_since: None,
                request: request.key.clone().map(|key| RequestKey {
                    key,
                    time: request.time,
                }),
                group: place(number),
                job: request.job.clone(),
                from: request.from.clone(),
                taking: Taking {
                    now_per_hour: offer
                        .more
                        .now_per_hour
                        .filter(|now| *now < offer.price_per_hour),
                    gives_notice: (is_spot && self.provider.notice_check().is_none())
                        .then_some(false),
                    stands_still: is_spot && self.provider.stands_still_when_taken(),
                    ..Taking::default()
                },
            }),
        };
        Ok((1..).zip(ids).map(one).collect())
    }
}

fn no_server() -> Refusal {
    Refusal::internal("A request came to no server")
}

/// What this offer costs beside its hours, for what is asked for. An amount that is too large to count becomes the
/// largest there is, so that no cap lets it through.
fn beside(offer: &Offer, request: &Request, provider: &str) -> Beside {
    let each = offer.more.traffic_out_per_gib;
    let traffic = each.zip(request.traffic_out_gib);
    let sends = request.sends.as_ref();
    let from = (provider, request.region.as_str());
    let saves = sends.and_then(|sends| Sends::cost(&sends.to, from, each));
    Beside {
        least: offer.more.least,
        traffic_gib: request.traffic_out_gib,
        traffic: traffic.map(|(each, gib)| Usd::from_micros(each.micros().saturating_mul(gib))),
        traffic_each: offer.more.traffic_out_per_gib,
        copied: Usd::ZERO,
        saves: SavesCost {
            most: saves.unwrap_or_default(),
            ..SavesCost::default()
        },
    }
}

/// The most that a server costs until the end that money is set aside for.
pub(crate) fn most(record: &Record) -> Result<Usd, Refusal> {
    let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
    cost_with(server, record.created_at, server.reserved_end)
}

/// Refuses when this many servers pass the limit that came with their request.
pub(crate) fn within(most: Usd, servers: usize, max_usd: Option<Usd>) -> Result<(), Refusal> {
    let Some(max) = max_usd.filter(|max| most > *max) else {
        return Ok(());
    };
    let (who, its) = if servers == 1 {
        ("It".to_owned(), "its")
    } else {
        (count(servers, "server"), "their")
    };
    Err(Refusal::new(
        Cause::CapReached,
        format!("{who} could cost {most} until {its} end, and the limit is {max}"),
        "Ask for a shorter time or a cheaper type, or raise the limit",
    ))
}
