//! What the account says about a start before anybody agrees to it: whether its quotas have room, and whether it has
//! paid for such a server already.
//!
//! Every limit before a start is asked here, for one server, for several and for a command on a new one. First come
//! those that anyrig's own records answer: a sign of a block, how many servers and starts the provider lets an account
//! have, how long one may run, and the caps. The quotas come after them, so a start that is refused anyway asks nobody.
//!
//! A start that certainly has no room is refused before the provider is asked for the server, with the ways out, and
//! of several servers no more are started than have room. What could not be found out never stops one. The provider has the last word on both when it is asked.

mod ways;

use std::{collections::BTreeMap, thread, time::Duration};

use anyrig_lifecycle::{Full, GroupQuote, Lifecycle, Request, Size};
use anyrig_provider_contract::Offer;
use anyrig_store::Store;
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    server::{Capacity, Server},
    specs::Specs,
    words::count as counted,
};
use schemars::JsonSchema;
use serde::Serialize;

use self::ways::{Ways, elsewhere, is_alike};
use crate::{
    quota::{self, Room, room_for},
    reserved::{self, Covered, Paid},
    room::Line,
    run,
    share::Heard,
    whose::Place,
};

/// How many types a refusal names that have room.
const NAMED: usize = 3;

/// What was found out. All of it is only said, and nothing is decided by it later.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Beforehand {
    /// How much room the quotas have, in words, or why nobody can tell. Nothing where the provider has none, and
    /// nothing where there is not enough, because that is said beside the number of servers.
    pub quota: Option<String>,
    /// Whether the account has paid for all of these servers already.
    pub covered: Covered,
    /// The same in words, where there is something to say.
    pub reservation: Option<String>,
}

/// Does this work on a thread of its own and waits for it. What is shared between programs waits for files, which
/// the work around it cannot do.
pub(crate) fn apart<T: Send>(
    work: impl Future<Output = Result<T, Refusal>> + Send,
) -> Result<T, Refusal> {
    thread::scope(|scope| scope.spawn(|| run(work)).join())
        .unwrap_or_else(|_| Err(Refusal::internal("The question to the provider broke off")))
}

/// What the start would do, and what the account says about it. Where a quota has room for fewer servers, `request`
/// has that from here on, so what follows from it starts no more than there is room for. It refuses when fewer have
/// room than will do.
pub async fn quote(
    life: &Lifecycle<'_>,
    request: &mut Request,
    size: Option<Size>,
) -> Result<(GroupQuote, Beforehand), Refusal> {
    request.room = None;
    let quote = life.quote_group(request, size).await?;
    if quote.is_reused {
        return Ok((quote, Beforehand::default()));
    }
    let (said, full) = ask(life, &quote.servers).await?;
    if full.is_none() {
        return Ok((quote, said));
    }
    request.room = full;
    Ok((life.quote_group(request, size).await?, said))
}

/// Asks for both, for servers of one kind that a start would make. The second answer is the quota that certainly has
/// no room for all of them.
async fn ask(
    life: &Lifecycle<'_>,
    servers: &[Record],
) -> Result<(Beforehand, Option<Full>), Refusal> {
    let first = servers.first();
    let Some((record, server)) = first.and_then(|record| Some((record, record.server()?))) else {
        return Ok((Beforehand::default(), None));
    };
    let count = u32::try_from(servers.len()).unwrap_or(u32::MAX);
    let profile = record.account.profile.as_str();
    let place = Place::of_a_start(life, profile, &server.region, reserved::LIST);
    let mut said = Beforehand::default();
    let mut held = 0;
    if let Some(paid) = Paid::of(life, &place, server.capacity)? {
        let its = paid.covers(&server.server_type, count);
        said.reservation = its.says(count, paid.old.as_deref());
        said.covered = its.covered;
        held = its.held;
    }
    let (quota, full) = room(life, (server, profile), count.into(), held.into()).await?;
    said.quota = quota;
    Ok((said, full))
}

/// How much room the quotas have.
enum Fits {
    /// In words.
    All(String),
    Some(Full),
}

/// What the quotas say about it, in words, or how many have room. A refusal needs an answer that the provider gave to
/// this very question, because since an older one a server may have ended. Room in an old answer is said with its age.
/// Whatever else is in doubt is left to the provider. So are the `held` servers that may get a machine which the
/// account holds already, because a provider counts that one as used before a server is in it.
async fn room(
    life: &Lifecycle<'_>,
    of: (&Server, &str),
    count: u64,
    held: u64,
) -> Result<(Option<String>, Option<Full>), Refusal> {
    let mut place = Place::of_a_start(life, of.1, &of.0.region, quota::LIST);
    let unknown = |why: &str| {
        let why = why.trim_end_matches('.');
        Ok((
            Some(format!("not known, so the provider decides. {why}")),
            None,
        ))
    };
    let mut offers = None;
    loop {
        let (told, old) = match quota::for_a_start(&place) {
            Ok(Some(Heard { answer, old })) if !answer.quotas.is_empty() => (answer, old),
            Ok(_) => return Ok((None, None)),
            Err(why) => return unknown(&why.message),
        };
        let offers = match &mut offers {
            Some(offers) => offers,
            none => {
                let all = anyrig_lifecycle::offers(life.provider, place.region, life.config);
                none.insert(all.await.unwrap_or_default())
            }
        };
        // The provider's answer cannot have these.
        let started = asked_for(life.store, &place, |record, _| record.created_at > told.at)?;
        match under(life, of, &told.quotas, offers, &started, (count, held)) {
            Fits::Some(_) if !told.is_new && place.fresh.is_zero() => {
                return unknown("The provider's last answer is an old one");
            }
            Fits::Some(_) if !told.is_new => place.fresh = Duration::ZERO,
            Fits::Some(full) => return Ok((None, Some(full))),
            Fits::All(says) => {
                let old = old.map(|old| format!(". {old}")).unwrap_or_default();
                return Ok((Some(says + &old), None));
            }
        }
    }
}

/// The open servers of this login in this region that this computer asked for, as far as `is_meant` says so.
pub(crate) fn asked_for(
    store: &Store,
    place: &Place<'_>,
    is_meant: impl Fn(&Record, &Server) -> bool,
) -> Result<Vec<Server>, Refusal> {
    let open = store.list(true)?.sound;
    let ours = open.iter().filter(|record| {
        record.account.provider == place.provider.name() && record.account.profile == place.profile
    });
    let ours = ours.filter_map(|record| Some((record, record.server()?)));
    let meant =
        ours.filter(|(record, server)| server.region == place.region && is_meant(record, server));
    Ok(meant.map(|(_, server)| server.clone()).collect())
}

/// The servers that a provider's answer did not count yet, with what each one has.
pub(crate) fn running(
    started: &[Server],
    specs: impl Fn(&str, Capacity) -> Specs,
) -> Vec<(String, Specs, Capacity)> {
    let its = started.iter().map(|its| {
        let has = specs(&its.server_type, its.capacity);
        (its.server_type.clone(), has, its.capacity)
    });
    its.collect()
}

/// How much room there is, in words, or for how many, with the ways out.
fn under(
    life: &Lifecycle<'_>,
    (server, profile): (&Server, &str),
    quotas: &[anyrig_provider_contract::Quota],
    offers: &[Offer],
    started: &[Server],
    (count, held): (u64, u64),
) -> Fits {
    let known: BTreeMap<(&str, bool), &Specs> = offers
        .iter()
        .map(|offer| {
            (
                (offer.server_type.as_str(), offer.capacity == Capacity::Spot),
                &offer.specs,
            )
        })
        .collect();
    let specs = |name: &str, how: Capacity| {
        let its = known.get(&(name, how == Capacity::Spot));
        its.map(|its| (*its).clone()).unwrap_or_default()
    };
    let running = running(started, specs);
    let its = specs(&server.server_type, server.capacity);
    let wanted = (server.server_type.as_str(), &its, server.capacity);
    match room_for(quotas, wanted, count, &running) {
        Room::NotKnown => Fits::All("not known, so the provider decides".to_owned()),
        Room::For(u64::MAX) => Fits::All("no quota limits this type".to_owned()),
        Room::For(more) => Fits::All(format!("there is room for {more} of them")),
        Room::Full { fits, .. } if fits.saturating_add(held) >= count => Fits::All(format!(
            "there is room for {fits} of them beside the machines that your account holds already, so the \
             provider decides"
        )),
        Room::Full {
            quota,
            takes,
            used,
            fits,
        } => {
            let fit = |offer: &&Offer| {
                let one = (offer.server_type.as_str(), &offer.specs, offer.capacity);
                offer.capacity == server.capacity
                    && offer.server_type != server.server_type
                    && is_alike(&offer.specs, &its)
                    && matches!(room_for(quotas, one, count, &running), Room::For(_))
            };
            let mut others: Vec<_> = offers.iter().filter(fit).collect();
            others.sort_by(|a, b| {
                let key = |its: &Offer| (its.price_per_hour, its.server_type.clone());
                key(a).cmp(&key(b))
            });
            let named = others.iter().take(NAMED);
            let ways = Ways {
                types: named.map(|its| its.server_type.clone()).collect(),
                accounts: elsewhere(life, server, profile, &its, count),
                more: quota.more.as_deref(),
            };
            let (servers, more) = (fits.saturating_add(held), fits.saturating_add(1));
            let asked = if more == 1 {
                format!("one {} needs {takes}", server.server_type)
            } else {
                format!(
                    "{} of the type {} need {}",
                    counted(usize::try_from(more).unwrap_or(usize::MAX), "server"),
                    server.server_type,
                    takes.saturating_mul(more)
                )
            };
            let why = Refusal::new(
                Cause::QuotaFull,
                format!(
                    "The quota \"{}\" in {} is too small: {used} of {} {} are used, and {asked}",
                    quota.name, server.region, quota.most, quota.measure
                ),
                ways.text(),
            );
            Fits::Some(Full {
                servers: usize::try_from(servers).unwrap_or(usize::MAX),
                why,
            })
        }
    }
}

impl Beforehand {
    /// What a person reads before they agree.
    pub(crate) fn lines(&self) -> Vec<Line> {
        let quota = self.quota.iter().map(|says| ("Quota", says.clone()));
        let paid = self.reservation.iter();
        quota
            .chain(paid.map(|says| ("Paid already", says.clone())))
            .collect()
    }
}
