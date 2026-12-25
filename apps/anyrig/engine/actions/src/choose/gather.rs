//! Everything that could run a job, with its price, the room under the caps and what the accounts have left.
//! Only questions stand here, and one provider that says nothing holds up no other.

use std::collections::BTreeMap;

use anyrig_caps::Book;
use anyrig_catalog::{
    choosing::{Candidate, Closed, Job, Out, Place, Room, World},
    lists::{self, known_price},
};
use anyrig_provider_contract::{Provider, link::Identity};
use anyrig_store::catalog::{ListKey, OfferRow};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    server::Capacity,
    words::plain,
};
use jiff::SignedDuration;

use super::{
    Chosen, Machine, Pays, Wish, allowance, credits,
    nearer::{Nearer, nearer},
    source::Origin,
};
use crate::{
    Engine, Providers,
    lists::{Around, Asking, Named, meant, read},
    places::{Far, Looking, is_anywhere},
    project,
    room::covers,
    run, types,
};

/// What was found.
pub(super) struct Found {
    pub(super) world: World,
    pub(super) notes: Vec<String>,
    /// The credits that may have less than it seems, because something that anyrig does not see may use them too.
    pub(super) unsure: Vec<String>,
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
        && wish.from == server.from
        && fits_still(engine, wish, record)?;
    if !is_same {
        return Ok(None);
    }
    let machine = Machine {
        name: format!("{} in {}", plain(&server.server_type), plain(name)),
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
    let list = read(&engine.store, &engine.config, &key)?;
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

pub(super) fn closed(named: &Named, out: Out, why: &Refusal) -> Closed {
    Closed {
        account: named.0.clone(),
        out,
        why: why.clone(),
    }
}

/// Which accounts may be the answer, from what their providers are and what the records say. Nobody is asked about one
/// that is closed: the project does not allow it, this version cannot rent there, it has the machines of strangers or
/// gives sessions and nobody named it, or it lets no server more be started. For the others it says what holds for each
/// of their machines.
fn open(
    engine: &Engine,
    providers: Providers,
    named: &Named,
    (job, from): (&Job, Option<&Origin>),
) -> Result<Its, Closed> {
    let (name, account) = named;
    if let Err(wrong) = project::may_pay(&engine.config, name, account) {
        return Err(closed(named, Out::ProjectForbids, &wrong.refusal));
    }
    from.map_or(Ok(()), |from| from.may_lie_at(named))?;
    let is_named = job.account.as_ref().is_some_and(|its| its.account == *name);
    let (provider, is_session) = rents(engine, providers, named, is_named)?;
    from.map_or(Ok(()), |from| from.lies_at(named, &*provider))?;
    let takes = engine.life(&*provider);
    let time = job.end.duration_since(job.start);
    let takes = run(takes.takes_a_start(&account.profile, job.at_least, time));
    takes.map_err(|why| closed(named, Out::Refused, &why))?;
    Ok(Its {
        is_session,
        gives_notice: provider.notice_check().is_some(),
        may_be_spot: engine
            .life(&*provider)
            .is_watched_enough(Capacity::Spot)
            .is_ok(),
    })
}

/// The provider of an account that rents servers, and whether they are sessions. One with sessions or with the machines
/// of strangers is refused unless somebody named it.
fn rents(
    engine: &Engine,
    providers: Providers,
    named: &Named,
    is_named: bool,
) -> Result<(Box<dyn Provider>, bool), Closed> {
    let (name, account) = named;
    let provider = providers.of(account, &engine.home).map_err(|why| {
        let out = if (providers.is_built)(&account.provider) {
            Out::NoAnswer
        } else {
            Out::NotBuilt
        };
        closed(named, out, &why)
    })?;
    let title = (providers.title)(&account.provider);
    let (abilities, is_session) = (
        provider.abilities(),
        provider.identity() == Identity::ByProvider,
    );
    // One without ssh is known by its provider's own connection, so it needs no keys.
    if !abilities.starts_and_ends || !abilities.takes_keys && !is_session {
        let why = Refusal::new(
            Cause::Unsupported,
            format!(
                "{title} cannot give a server its keys with the start, so nothing is started there"
            ),
            "Name an account of another provider",
        );
        return Err(closed(named, Out::NotBuilt, &why));
    }
    if is_session && !is_named {
        let why = Refusal::new(
            Cause::NotOptedIn,
            format!(
                "Account {name} gives sessions and no servers: nobody can log in with ssh, and {title} may end one at \
                 any time. So none is taken unless you name it"
            ),
            format!("Name it with --account {name} when a session will do"),
        );
        return Err(closed(named, Out::Session, &why));
    }
    // A project file names the providers that it allows, and this one passed that above.
    let is_agreed = is_named || engine.config.project.is_some();
    if provider.is_strangers_machine() && !is_agreed {
        let why = Refusal::new(
            Cause::NotOptedIn,
            format!(
                "The machines of account {name} belong to strangers, who can read every file and every command on \
                 them, so none is taken unless you name it"
            ),
            format!(
                "Name it with --account {name}, or list {} in the `providers` of the project's anyrig.toml",
                account.provider
            ),
        );
        return Err(closed(named, Out::Strangers, &why));
    }
    Ok((provider, is_session))
}

/// The logins that somebody agrees to with this wish: the one that they or their config named, or without a name every
/// one that a choice may take. An account that is added later is none of them.
pub(super) fn agreed(
    engine: &Engine,
    providers: Providers,
    wish: &Wish,
) -> Result<Vec<Pays>, Refusal> {
    let config = &engine.config;
    let only = wish.named(config).map(|its| its.account);
    let mut all = meant(config, only.as_deref())?;
    all.retain(|named| {
        let is_named = only.is_some();
        project::may_pay(config, &named.0, &named.1).is_ok()
            && rents(engine, providers, named, is_named).is_ok()
    });
    let pays = |(_, account): Named| Pays {
        provider: account.provider,
        profile: account.profile,
    };
    Ok(all.into_iter().map(pays).collect())
}

/// What holds for every machine of an account.
#[derive(Clone, Copy, Debug)]
struct Its {
    /// It lends sessions.
    is_session: bool,
    /// Something says beforehand that a Spot server is taken back.
    gives_notice: bool,
    /// Somebody ends a Spot server that was taken back, where it only stands still then.
    may_be_spot: bool,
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
    (name, account): &Named,
    its: Its,
    row: OfferRow,
    km: Option<u32>,
    is_fresh: bool,
) -> Candidate {
    let needs_service = row.capacity == Capacity::Spot && !its.may_be_spot;
    let barred = [
        needs_service.then_some(Out::NeedsService),
        (!is_fresh).then_some(Out::TooOld),
    ];
    Candidate {
        is_home_region: account.region.as_ref() == Some(&row.region),
        price_per_hour: known_price(&row),
        place: Place {
            account: name.clone(),
            provider: account.provider.clone(),
            region: row.region,
            server_type: row.server_type,
            capacity: row.capacity,
        },
        specs: row.specs,
        now_per_hour: row.now,
        gives_notice: its.gives_notice,
        least: row.least,
        traffic_out_per_gib: row.traffic_out,
        after_end_per_hour: row.after_end,
        host: row.host,
        until: row.until,
        most_servers: row.most_servers,
        // Only the account itself can say these two, and it is asked once it is known who could run the job.
        paid: None,
        quota: None,
        is_session: its.is_session,
        distance_km: km,
        barred: barred.into_iter().flatten().next(),
    }
}

/// Who is asked about this job.
struct Whom {
    asked: Vec<Named>,
    /// What holds for the machines of each of these.
    its: BTreeMap<String, Its>,
}

/// The accounts that may have something for this job. What is left of the caps, and who is closed, goes into the world.
fn whom(
    engine: &Engine,
    providers: Providers,
    wish: &Wish,
    (job, from): (&Job, Option<&Origin>),
    world: &mut World,
) -> Result<Whom, Refusal> {
    let config = &engine.config;
    let mut accounts = meant(config, None)?;
    if let Some(among) = &wish.among {
        accounts.retain(|(_, account)| {
            let mut among = among.iter();
            among.any(|one| one.is(&account.provider, &account.profile))
        });
    }
    let mut all_its = BTreeMap::new();
    let mut asked = Vec::new();
    for named in accounts {
        match open(engine, providers, &named, (job, from)) {
            Ok(its) => {
                all_its.insert(named.0.clone(), its);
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
    for (name, room) in rooms(engine, wish, job, asked.iter())? {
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
    Ok(Whom {
        asked,
        its: all_its,
    })
}

/// Asks everybody that could have something for this job.
pub(super) fn gather(
    engine: &Engine,
    providers: Providers,
    wish: &Wish,
    job: &Job,
    from: Option<&Origin>,
) -> Result<Found, Refusal> {
    let config = &engine.config;
    let around = Around {
        providers,
        home: &engine.home,
        config,
        store: &engine.store,
        now: job.start,
        asking: wish.asking,
        limit: types::LIMIT,
    };
    let mut world = World::default();
    let Whom { asked, its } = whom(engine, providers, wish, (job, from), &mut world)?;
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
                    _ => Out::NoAnswer,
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
        let named = asked.iter().find(|(name, _)| *name == got.account);
        let Some((named, its)) = named.zip(its.get(&got.account).copied()) else {
            continue;
        };
        let is_meant = meant.is_none_or(|its| its == got.account);
        if let Some(why) = got.problem.as_ref().filter(|_| is_meant) {
            notes.push(format!("{}: {}", got.account, why.message));
            if got.list.is_none() {
                world.closed.push(closed(named, Out::NoAnswer, why));
            }
        }
        if let Some(why) = got.old.as_ref().filter(|_| is_meant) {
            notes.push(format!("{}: an old list. {why}.", got.account));
        }
        let mut offers = got.list.map(|list| list.offers).unwrap_or_default();
        offers.retain(|row| {
            let mut but = wish.but.iter();
            !but.any(|one| {
                one.pays.is(&named.1.provider, &named.1.profile)
                    && one.region == row.region
                    && one.server_type == row.server_type
                    && one.paid.allowed().takes(row.capacity)
            })
        });
        let priced = match from {
            None => offers.into_iter().map(|row| (row, None)).collect(),
            Some(from) => match from.with_disk(engine, named, offers) {
                Ok(priced) => priced,
                Err(why) => {
                    notes.push(format!("{}: {}", got.account, why.message));
                    world.closed.push(closed(named, Out::NoAnswer, &why));
                    continue;
                }
            },
        };
        world
            .candidates
            .extend(priced.into_iter().map(|(row, barred)| {
                let km = far.km(&got.provider, &row.region);
                let mut one = candidate(named, its, row, km, got.is_fresh);
                one.barred = barred.or(one.barred);
                one
            }));
    }
    // Who was not named is only shown beside it, so nobody waits for what those have.
    let first = asked
        .iter()
        .filter(|(name, _)| meant.is_none_or(|its| its == name));
    let first: Vec<_> = first.cloned().collect();
    notes.extend(allowance::look(
        engine,
        job,
        wish.asking,
        &first,
        &mut world.candidates,
    )?);
    // Of a named account alone a person can do something about what is closed.
    if let Some(name) = meant {
        world.closed.retain(|one| one.account == name);
    }
    let known = credits::of(engine, wish.asking, &first)?;
    world.credits = known.credits;
    notes.extend(known.notes);
    if job.traffic_out_gib.is_none() {
        notes.push("What it sends to the internet is not counted.".to_owned());
    }
    // What starts from an image runs only where that lies.
    let nearer = match from {
        None => Some(nearer(&around, wish, job, &asked)?),
        Some(_) => None,
    };
    Ok(Found {
        world,
        notes,
        unsure: known.unsure,
        nearer,
    })
}
