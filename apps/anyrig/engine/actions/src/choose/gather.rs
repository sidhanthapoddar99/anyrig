//! Everything that could run a job, with its price, the room under the caps and what the accounts have left.
//! Only questions stand here, and one provider that says nothing holds up no other.

use std::collections::BTreeMap;

use anyrig_caps::Book;
use anyrig_catalog::{
    choosing::{Candidate, Closed, Job, Out, Place, Room, World},
    lists,
};
use anyrig_store::catalog::{ListKey, OfferRow};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    specs::Specs,
    words::plain,
};
use jiff::SignedDuration;

use super::{
    Chosen, Machine, Wish, credits,
    nearer::{Nearer, nearer},
};
use crate::{
    Engine, Providers,
    lists::{Around, Asking, Named, meant},
    places::{Far, Looking, is_anywhere},
    project,
    room::covers,
    types,
};

/// What was found.
pub(super) struct Found {
    pub(super) world: World,
    pub(super) notes: Vec<String>,
    /// Where else the job would fit.
    pub(super) nearer: Option<Nearer>,
}

/// The open server that this request key has, when it is what is asked for. A repeat has to be the same request,
/// although another machine would be chosen by now, so this is looked for before anything else.
pub(super) fn holder(engine: &Engine, wish: &Wish) -> Result<Option<Chosen>, Refusal> {
    let Some(key) = &wish.key else {
        return Ok(None);
    };
    let open = engine.store.list(true)?.sound;
    let is_its = |record: &&Record| {
        let request = record.server().and_then(|server| server.request.as_ref());
        record.requester == engine.node && request.is_some_and(|its| its.key == *key)
    };
    let Some(record) = open.iter().find(is_its) else {
        return Ok(None);
    };
    let account = &record.account;
    let named = engine
        .config
        .account_of(&account.provider, &account.profile);
    let (Some(server), Some((name, _))) = (record.server(), named) else {
        return Ok(None);
    };
    let same = |asked: Option<&String>, its: &str| {
        asked.is_none_or(|asked| asked == its || asked == crate::ANY)
    };
    let is_same = same(wish.account.as_ref(), name)
        && same(wish.region.as_ref(), &server.region)
        && same(wish.server_type.as_ref(), &server.server_type)
        && wish.capacity.takes(server.capacity)
        && fits_still(engine, wish, record)?;
    if !is_same {
        return Ok(None);
    }
    let machine = Machine {
        name: format!("{} in {}", plain(&server.server_type), plain(name)),
        own_server: None,
        account: Some(name.to_owned()),
        provider: Some(account.provider.clone()),
        region: Some(server.region.clone()),
        server_type: Some(server.server_type.clone()),
        capacity: Some(server.capacity),
        ..Machine::default()
    };
    let request = server.request.as_ref();
    let time = wish.time.or(request.map(|its| its.time));
    let time = time.unwrap_or(SignedDuration::ZERO);
    Ok(Some(Chosen::holder(machine, record.id.as_str(), time)))
}

/// Whether the type of this server has what is needed, as far as the kept list says. A type that stands in no
/// list any more is taken for the same, because the server runs.
fn fits_still(engine: &Engine, wish: &Wish, record: &Record) -> Result<bool, Refusal> {
    let (Some(need), Some(server)) = (&wish.need, record.server()) else {
        return Ok(true);
    };
    let key = ListKey {
        provider: record.account.provider.clone(),
        profile: record.account.profile.clone(),
        region: server.region.clone(),
    };
    let list = lists::read(&engine.store, &key)?;
    let offers = list.map(|list| list.offers).unwrap_or_default();
    let its = offers
        .iter()
        .find(|offer| offer.server_type == server.server_type && offer.capacity == server.capacity);
    Ok(its.is_none_or(|offer| need.fits(&offer.specs, server.price_per_hour)))
}

/// Makes the next choice ask for this list again, because a start found something else than it says.
pub(super) fn forget(engine: &Engine, machine: &Machine, why: &Refusal) -> Result<(), Refusal> {
    let account = machine.account.as_ref();
    let account = account.and_then(|name| engine.config.accounts.get(name));
    let (Some(account), Some(region)) = (account, &machine.region) else {
        return Ok(());
    };
    let its = engine.store.lists()?.into_iter().map(|row| row.key);
    for key in its.filter(|key| {
        key.provider == account.provider
            && key.profile == account.profile
            && (key.region == *region || key.region == crate::ANY)
    }) {
        lists::keep(&engine.store, &key, Err(why), engine.now())?;
    }
    Ok(())
}

fn closed(named: &Named, out: Out, why: &Refusal) -> Closed {
    Closed {
        account: named.0.clone(),
        out,
        why: why.clone(),
    }
}

/// What nobody has to be asked about: accounts that the project does not allow, providers that this version cannot
/// rent from, and the machines of strangers that nobody named.
fn open(engine: &Engine, providers: Providers, named: &Named, job: &Job) -> Result<bool, Closed> {
    let (name, account) = named;
    if let Err(wrong) = project::may_pay(&engine.config, &named.0, account) {
        return Err(closed(named, Out::ProjectForbids, &wrong.refusal));
    }
    let provider = engine
        .provider(&account.provider, &account.profile)
        .map_err(|why| {
            let out = if (providers.is_built)(&account.provider) {
                Out::TooOld
            } else {
                Out::NotBuilt
            };
            closed(named, out, &why)
        })?;
    let abilities = provider.abilities();
    if abilities.starts_and_ends && !abilities.takes_keys {
        let title = (providers.title)(&account.provider);
        let why = Refusal::new(
            Cause::Unsupported,
            format!(
                "{title} cannot give a server its keys with the start, so nothing is started there"
            ),
            "Name an account of another provider",
        );
        return Err(closed(named, Out::NotBuilt, &why));
    }
    // A project file names the providers that it allows, and passed that above.
    let is_named = job.account.as_ref().is_some_and(|its| its.account == *name);
    let is_agreed = is_named || engine.config.project.is_some();
    if provider.is_strangers_machine() && !is_agreed {
        let why = Refusal::new(
            Cause::NotOptedIn,
            format!(
                "The machines of account {name} belong to strangers, who can read every file and every command on \
                 them, so none is taken unless you name it"
            ),
            format!("Name it with --account {name} when you want one"),
        );
        return Err(closed(named, Out::Strangers, &why));
    }
    // Where nothing is started, the machines are the person's own.
    Ok(!abilities.starts_and_ends)
}

/// The room under the caps for each account, as a start finds it. Where every start would be refused, its refusal
/// stands there instead, because it says nothing of the other accounts.
fn rooms<'a>(
    engine: &Engine,
    wish: &Wish,
    job: &Job,
    accounts: impl Iterator<Item = &'a Named>,
) -> Result<BTreeMap<String, Result<Room, Refusal>>, Refusal> {
    let mut lost = engine.home.proofs()?;
    let records = engine.store.list(false)?;
    lost.retain(|id| !records.know(id));
    let (config, now) = (&engine.config, engine.now());
    let book = Book::open(&records, &lost, config, now, &engine.times().zone)?;
    let project = config.project.as_ref().map(|project| project.name.as_str());
    let is_in_time = book.check_end_in(project, job.end);
    let mut rooms = BTreeMap::new();
    for (name, _) in accounts {
        let room = is_in_time.clone();
        let room = match room.and_then(|()| book.smallest(name, project)) {
            Ok(Some(room)) => room,
            Ok(None) => continue,
            Err(why) => {
                rooms.insert(name.clone(), Err(why));
                continue;
            }
        };
        let its = Room {
            cap: format!(
                "the cap of {}",
                covers(
                    room.account.as_deref(),
                    room.project.as_deref(),
                    room.span.into()
                )
            ),
            left: room.left,
        };
        let own = wish.max_usd.filter(|most| *most < its.left);
        let its = own.map_or(its, |left| Room {
            cap: "the limit that you gave".to_owned(),
            left,
        });
        rooms.insert(name.clone(), Ok(its));
    }
    Ok(rooms)
}

fn candidate(
    named: &Named,
    is_own: bool,
    row: OfferRow,
    km: Option<u32>,
    is_fresh: bool,
) -> Candidate {
    let (name, account) = named;
    Candidate {
        is_home_region: account.region.as_ref() == Some(&row.region),
        place: if is_own {
            Place::Own {
                server: row.server_type,
                // How busy it is, nobody said.
                free_cpus: None,
            }
        } else {
            Place::Rented {
                account: name.clone(),
                provider: account.provider.clone(),
                region: row.region,
                server_type: row.server_type,
                capacity: row.capacity,
            }
        },
        specs: row.specs,
        price_per_hour: row.price,
        now_per_hour: row.now,
        least: row.least,
        traffic_out_per_gib: row.traffic_out,
        after_end_per_hour: row.after_end,
        host: row.host,
        until: row.until,
        distance_km: km,
        barred: (!is_fresh).then_some(Out::TooOld),
    }
}

/// Asks everybody that could have something for this job.
pub(super) fn gather(
    engine: &Engine,
    providers: Providers,
    wish: &Wish,
    job: &Job,
) -> Result<Found, Refusal> {
    let config = &engine.config;
    let around = Around {
        providers,
        home: &engine.home,
        store: &engine.store,
        now: job.start,
        asking: wish.asking,
        limit: types::LIMIT,
    };
    let accounts = meant(config, None)?;
    let mut world = World::default();
    let mut own = Vec::new();
    let mut asked = Vec::new();
    for named in accounts {
        match open(engine, providers, &named, job) {
            Ok(is_own) => {
                if is_own {
                    own.push(named.0.clone());
                }
                asked.push(named);
            }
            Err(closed) => world.closed.push(closed),
        }
    }
    if let Some(region) = wish.region.as_ref().filter(|region| *region != crate::ANY) {
        for (_, account) in &asked {
            project::region(config, Some(region), account).map_err(|wrong| wrong.refusal)?;
        }
    }
    let rents = asked.iter().filter(|(name, _)| !own.contains(name));
    for (name, room) in rooms(engine, wish, job, rents)? {
        match room {
            Ok(room) => {
                world.rooms.insert(name, room);
            }
            Err(why) => {
                asked.retain(|its| its.0 != name);
                world.closed.push(Closed {
                    account: name,
                    out: Out::Refused,
                    why,
                });
            }
        }
    }
    let regions: Vec<_> = wish.region.iter().cloned().collect();
    let near = wish.near.as_deref();
    // When somebody named the account, the others only show what it would be without that. For them the kept lists
    // are enough, so that nobody waits for an account that was not asked for.
    let meant = job.account.as_ref().map(|its| its.account.as_str());
    let (first, others): (Vec<_>, Vec<_>) = asked
        .iter()
        .cloned()
        .partition(|(name, _)| meant.is_none_or(|its| its == name));
    let quiet = Around {
        asking: Asking::Never,
        ..around
    };
    let mut all = Vec::new();
    let mut notes = Vec::new();
    for (around, accounts) in [(around, first), (quiet, others)] {
        if accounts.is_empty() {
            continue;
        }
        let looking = Looking::of(&around, config, accounts, &regions, near)?;
        let anywhere = looking.anywhere.iter();
        let anywhere = anywhere.filter(|name| meant.is_none_or(|its| its == *name));
        notes.extend(anywhere.map(|name| format!("{}.", is_anywhere(name))));
        world
            .closed
            .extend(looking.not_asked.into_iter().map(|one| {
                let why = one
                    .problem
                    .unwrap_or_else(|| Refusal::internal("It was not asked"));
                // An account that did not name its regions can still have all of them on.
                let out = match why.cause {
                    Cause::WrongRegion => Out::RegionOff,
                    _ => Out::TooOld,
                };
                Closed {
                    account: one.account,
                    out,
                    why,
                }
            }));
        all.extend(around.lists(&looking.wanted)?);
    }
    let far = Far::of(&around, near)?;
    for got in all {
        let Some(named) = asked.iter().find(|(name, _)| *name == got.account) else {
            continue;
        };
        let is_meant = meant.is_none_or(|its| its == got.account);
        if let Some(why) = got.problem.as_ref().filter(|_| is_meant) {
            notes.push(format!("{}: {}", got.account, why.message));
            if got.list.is_none() {
                world.closed.push(closed(named, Out::TooOld, why));
            }
        }
        let is_own = own.contains(&got.account);
        let offers = got.list.map(|list| list.offers).unwrap_or_default();
        world.candidates.extend(offers.into_iter().map(|row| {
            let km = far.km(&got.provider, &row.region);
            candidate(named, is_own, row, km, got.is_fresh)
        }));
    }
    if wish.own_too {
        world.candidates.extend(own_servers(engine));
    }
    // Of a named account alone a person can do something about what is closed.
    if let Some(name) = meant {
        world.closed.retain(|one| one.account == name);
    }
    let (its, more) = credits::of(engine, &around, &asked)?;
    world.credits = its;
    notes.extend(more);
    if job.traffic_out_gib.is_none() {
        notes.push("What it sends to the internet is not counted.".to_owned());
    }
    let nearer = Some(nearer(&around, wish, job, &asked)?);
    Ok(Found {
        world,
        notes,
        nearer,
    })
}

/// The person's own servers in the config. This version cannot look at them, so nobody knows what they have, and
/// each one is named as left out instead of being missing without a word.
fn own_servers(engine: &Engine) -> impl Iterator<Item = Candidate> {
    engine
        .config
        .servers
        .iter()
        .map(|(name, server)| Candidate {
            place: Place::Own {
                server: name.clone(),
                free_cpus: None,
            },
            specs: Specs::default(),
            price_per_hour: server.usd_per_hour.unwrap_or_default(),
            now_per_hour: None,
            least: None,
            traffic_out_per_gib: None,
            after_end_per_hour: None,
            host: None,
            until: None,
            distance_km: None,
            is_home_region: false,
            barred: Some(Out::NotBuilt),
        })
}
