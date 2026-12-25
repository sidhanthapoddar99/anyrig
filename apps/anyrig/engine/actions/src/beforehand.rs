//! What the account says about a start before anybody agrees to it: whether its quotas have room, and whether it has
//! paid for such a server already.
//!
//! A start that certainly has no room is refused here, before the provider is asked for the server, with the ways
//! out. What could not be found out never stops one. The provider has the last word on both when it is asked.

mod ways;

use std::{collections::BTreeMap, thread, time::Duration};

use anyrig_lifecycle::{Lifecycle, Quote};
use anyrig_provider_contract::Offer;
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
    run,
    share::Heard,
    whose::Place,
};

/// How many types a refusal names that have room.
const NAMED: usize = 3;

/// What was found out. All of it is only said, and nothing is decided by it later.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Beforehand {
    /// How much room the quotas have, in words, or why nobody can tell. Nothing where the provider has none.
    pub quota: Option<String>,
    /// Whether the account has paid for such a server already.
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

/// Asks for both. It refuses only when a quota certainly has no room for so many servers.
pub async fn ask(life: &Lifecycle<'_>, quote: &Quote, count: u64) -> Result<Beforehand, Refusal> {
    let Some(server) = quote.record.server().filter(|_| !quote.is_reused) else {
        return Ok(Beforehand::default());
    };
    let profile = quote.record.account.profile.as_str();
    let place = Place::of_a_start(life, profile, &server.region, reserved::LIST);
    let mut said = Beforehand::default();
    if let Some(paid) = Paid::of(life, &place, server.capacity)? {
        let (covered, by) = paid.covers(&server.server_type);
        // The people of a company share these, so it may be a server of somebody else's that gets it.
        said.reservation = by.map(|its| {
            let what = format!("your {} {}", its.kind, its.id);
            if covered == Covered::Yes {
                return format!(
                    "a place is free in {what}, which you pay for already. The caps still count the full price"
                );
            }
            let why = "Nobody can tell whether this server gets it or another one";
            let why = paid.old.as_deref().unwrap_or(why);
            format!("{what} may cover it. {why}")
        });
        said.covered = covered;
    }
    said.quota = room(life, (server, profile), count).await?;
    Ok(said)
}

/// What the quotas say about it, in words. A refusal needs an answer that the provider gave to this very question,
/// because since an older one a server may have ended. Room in an old answer is said with its age. Whatever else is in
/// doubt is left to the provider.
async fn room(
    life: &Lifecycle<'_>,
    of: (&Server, &str),
    count: u64,
) -> Result<Option<String>, Refusal> {
    let mut place = Place::of_a_start(life, of.1, &of.0.region, quota::LIST);
    let unknown = |why: &str| {
        let why = why.trim_end_matches('.');
        Ok(Some(format!("not known, so the provider decides. {why}")))
    };
    let mut offers = None;
    loop {
        let (told, old) = match quota::for_a_start(&place) {
            Ok(Some(Heard { answer, old })) if !answer.quotas.is_empty() => (answer, old),
            Ok(_) => return Ok(None),
            Err(why) => return unknown(&why.message),
        };
        let offers = match &mut offers {
            Some(offers) => offers,
            none => none.insert(life.provider.offers(place.region).await.unwrap_or_default()),
        };
        // The provider's answer cannot have these.
        let started = asked_for(life, &place, |record, _| record.created_at > told.at)?;
        match under(life, of, &told.quotas, offers, &started, count) {
            Err(_) if !told.is_new && place.fresh.is_zero() => {
                return unknown("The provider's last answer is an old one");
            }
            Err(_) if !told.is_new => place.fresh = Duration::ZERO,
            its => {
                let old = old.map(|old| format!(". {old}")).unwrap_or_default();
                return its.map(|says| Some(says + &old));
            }
        }
    }
}

/// The open servers of this login in this region that this computer asked for, as far as `is_meant` says so.
pub(crate) fn asked_for(
    life: &Lifecycle<'_>,
    place: &Place<'_>,
    is_meant: impl Fn(&Record, &Server) -> bool,
) -> Result<Vec<Server>, Refusal> {
    let open = life.store.list(true)?.sound;
    let ours = open.iter().filter(|record| {
        record.account.provider == place.provider.name() && record.account.profile == place.profile
    });
    let ours = ours.filter_map(|record| Some((record, record.server()?)));
    let meant =
        ours.filter(|(record, server)| server.region == place.region && is_meant(record, server));
    Ok(meant.map(|(_, server)| server.clone()).collect())
}

/// How much room there is, in words, or the refusal with the ways out.
fn under(
    life: &Lifecycle<'_>,
    (server, profile): (&Server, &str),
    quotas: &[anyrig_provider_contract::Quota],
    offers: &[Offer],
    started: &[Server],
    count: u64,
) -> Result<String, Refusal> {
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
    let running: Vec<_> = started
        .iter()
        .map(|its| {
            let has = specs(&its.server_type, its.capacity);
            (its.server_type.clone(), has, its.capacity)
        })
        .collect();
    let its = specs(&server.server_type, server.capacity);
    let wanted = (server.server_type.as_str(), &its, server.capacity);
    match room_for(quotas, wanted, count, &running) {
        Room::NotKnown => Ok("not known, so the provider decides".to_owned()),
        Room::For(u64::MAX) => Ok("no quota limits this type".to_owned()),
        Room::For(more) => Ok(format!("there is room for {more} of them")),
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
            let asked = if count == 1 {
                format!("one {} needs {takes}", server.server_type)
            } else {
                format!(
                    "{} of the type {} need {}",
                    counted(usize::try_from(count).unwrap_or(usize::MAX), "server"),
                    server.server_type,
                    takes.saturating_mul(count)
                )
            };
            let room = if count > 1 && fits > 0 {
                format!(". There is room for {fits} of them")
            } else {
                String::new()
            };
            Err(Refusal::new(
                Cause::QuotaFull,
                format!(
                    "The quota \"{}\" in {} is too small: {used} of {} {} are used, and {asked}{room}",
                    quota.name, server.region, quota.most, quota.measure
                ),
                ways.text(),
            ))
        }
    }
}
