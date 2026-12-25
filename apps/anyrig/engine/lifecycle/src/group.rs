//! Several servers of one kind, asked for as one. A single server goes the same way, as the only one of its
//! request.
//!
//! The caps are asked for all of them in one change of the database, one after the other, and each one counts for
//! the next. So a group never takes more room than there is, whoever else starts at the same moment. From then
//! on each has its own record, key, proof and end, and every step of one is the same as for a server alone.

use std::{cell::RefCell, path::PathBuf, time::Instant};

use anyrig_base::{files, lock::Lock, random, together::together};
use anyrig_caps::{Room, cost_with, sum};
use anyrig_store::{Records, Row};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::{Body, Record, Reservation},
    server::SavesCost,
    words::count,
};
use jiff::SignedDuration;

use crate::{
    Lifecycle, Request, Size, Stop, key, not_a_server,
    request::{at_least, most, within},
    stop::{Halt, nothing_started},
};

/// What the start of a group would do, before anybody agrees to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupQuote {
    /// What would be written down, first to last. The IDs are made up, unless `is_reused`: then they are the
    /// servers that have the request's key already.
    pub servers: Vec<Record>,
    pub is_reused: bool,
    /// The most that all of them together can cost until their end, also when the start comes a moment later and
    /// the provider's clock then holds a later end. Nothing when a record of that is missing.
    pub most: Option<Usd>,
    /// What would be left of each cap that covers them. Empty when nothing new would start.
    pub rooms: Vec<Room>,
    /// Why there is no room for all that were asked for.
    pub why_not_all: Option<Refusal>,
}

/// The servers of a group that answer ssh and have proved that they end by themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartedGroup {
    /// First to last, and never fewer than the caller said will do.
    pub servers: Vec<Record>,
    /// Those that there was room for and that did not come up.
    pub failed: Vec<NotStarted>,
    /// Why there was no room for all that were asked for.
    pub why_not_all: Option<Refusal>,
    /// They were there already, from an earlier request with the same key. No new money was taken.
    pub is_reused: bool,
    /// The most that all of them together can cost until their end. Nothing when a record of that is missing.
    pub most: Option<Usd>,
    /// What was left of each cap when their money was set aside. Empty for a reused group.
    pub rooms: Vec<Room>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotStarted {
    pub id: RecordId,
    pub name: String,
    pub why: Refusal,
}

/// How many of the wanted servers have room, beginning with the first.
struct Fit {
    count: usize,
    most: Usd,
    rooms: Vec<Room>,
    why_not_all: Option<Refusal>,
    /// What to set aside for each.
    reservations: Vec<Record>,
}

/// What came of setting money aside.
enum Reserved {
    /// It is done.
    New(Fit),
    /// The request key has these servers already.
    Before(Vec<RecordId>),
}

impl Lifecycle<'_> {
    /// Says what the start of a group would do, as [`Self::quote`] does it for one server. Without a size it is
    /// one server alone.
    pub async fn quote_group(
        &self,
        request: &Request,
        size: Option<Size>,
    ) -> Result<GroupQuote, Refusal> {
        self.takes_a_source(request)?;
        self.check_block(&request.profile).await?;
        let offer = self.offer(request, size).await?;
        let proofs = self.home.proofs()?;
        let mut records = self.store.list(false)?;
        // Which account the login opens is for the start to find out.
        let mut wanted = self.plan(request, size, "", &offer)?;
        let first = key::holders_of(&records, &wanted[0]);
        if let Some(one) = first.first() {
            let its = &one.account.account_id;
            wanted[0].account.account_id.clone_from(its);
            key::same_request(one, &wanted[0])?;
            let servers: Vec<Record> = first.into_iter().cloned().collect();
            let set_aside = |one: &Record| {
                let of_it = |all: &Record| match &all.body {
                    Body::Reservation(its) if its.server == one.id => Some(its.amount),
                    _ => None,
                };
                let amount = records.sound.iter().find_map(of_it)?;
                amount.checked_add(beyond(one))
            };
            let most = servers.iter().map(set_aside);
            return Ok(GroupQuote {
                most: most
                    .collect::<Option<Vec<_>>>()
                    .map(|all| sum(all.into_iter()))
                    .transpose()?,
                servers,
                is_reused: true,
                rooms: Vec::new(),
                why_not_all: None,
            });
        }
        self.can_start_from(&wanted[0], offer.specs.arch)?;
        let fit = self.fit(proofs, &mut records, &wanted, size, request)?;
        wanted.truncate(fit.count);
        let most = wanted.iter().map(|one| self.most_soon(one, request.time));
        let most = most.collect::<Result<Vec<_>, _>>()?;
        Ok(GroupQuote {
            servers: wanted,
            is_reused: false,
            most: Some(sum(most.into_iter())?),
            rooms: fit.rooms,
            why_not_all: fit.why_not_all,
        })
    }

    /// The most that this server can cost when it is asked for within the next moments, for the same time.
    fn most_soon(&self, record: &Record, time: SignedDuration) -> Result<Usd, Refusal> {
        let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
        let (from, end) = (record.created_at, server.reserved_end);
        let end = self.latest_soon(from, end, time);
        cost_with(server, from, end)
    }

    /// Starts several servers side by side, or without a size one alone. It gives those that are ready for use, or
    /// none: when fewer are ready than will do, all of them are ended before this returns. The same happens to
    /// what was started by the time somebody asks it to stop.
    pub async fn start_group(
        &self,
        request: &Request,
        size: Option<Size>,
        stop: &Stop,
    ) -> Result<StartedGroup, Refusal> {
        let began = Instant::now();
        self.takes_a_source(request)?;
        self.check_block(&request.profile).await?;
        loop {
            let offer = self.offer(request, size).await?;
            let account_id = self.provider.account_id().await?;
            let mut wanted = self.plan(request, size, &account_id, &offer)?;
            // A repeated request starts nothing, so what it once started from may be gone by now.
            if key::holders_of(&self.store.list(false)?, &wanted[0]).is_empty() {
                self.check_source(&wanted[0], offer.specs.arch).await?;
            }
            // Held until it is decided whether they stay, so a repeated request never gets one that is ended
            // a moment later.
            let mut locks = Vec::new();
            for one in &wanted {
                let path = self.home.lock(one.id.as_str());
                locks.push((path, self.lock(one.id.as_str()).await?));
            }
            let first = if stop.is_asked() {
                Err(nothing_started())
            } else {
                match self.reserve(&wanted, size, request) {
                    Ok(Reserved::New(fit)) => {
                        wanted.truncate(fit.count);
                        stop.is_for(wanted.iter().map(|one| one.id.clone()).collect());
                        forget(locks.split_off(fit.count))?;
                        return self.run_all(wanted, at_least(size), fit, stop).await;
                    }
                    Ok(Reserved::Before(first)) => Ok(first),
                    Err(why) => Err(why),
                }
            };
            forget(locks)?;
            let first = first?;
            let left = self.patience.saturating_sub(began.elapsed());
            let known = tokio::select! {
                known = self.first_servers(&first, at_least(size), left) => known?,
                // The first servers are another request's, so they stay.
                () = stop.comes() => return Err(nothing_started()),
            };
            if let Some(servers) = known {
                let most = servers.iter().map(|one| self.reserved(one));
                let most: Option<Vec<_>> = most.collect::<Result<_, _>>()?;
                return Ok(StartedGroup {
                    most: most.map(|all| sum(all.into_iter())).transpose()?,
                    servers,
                    failed: Vec::new(),
                    why_not_all: None,
                    is_reused: true,
                    rooms: Vec::new(),
                });
            }
        }
    }

    /// Finds room for as many of them as there is, one after the other. Each that has room counts for the next,
    /// so afterwards `records` holds them too. Refuses when fewer have room than will do. A quota of the provider's
    /// is one more limit here.
    fn fit(
        &self,
        proofs: Vec<RecordId>,
        records: &mut Records,
        wanted: &[Record],
        size: Option<Size>,
        request: &Request,
    ) -> Result<Fit, Refusal> {
        let mut fit = Fit {
            count: 0,
            most: Usd::ZERO,
            rooms: Vec::new(),
            why_not_all: None,
            reservations: Vec::new(),
        };
        for record in wanted {
            self.check_limits(records, &record.account, Some(&record.id))?;
            let amount = most(record)?;
            let together = sum([fit.most, amount].into_iter())?;
            let full = request.room.as_ref();
            let full = full.filter(|full| fit.count >= full.servers);
            let rooms = full
                .map_or(Ok(()), |full| Err(full.why.clone()))
                .and_then(|()| within(together, fit.count + 1, request.max_usd))
                .and_then(|()| {
                    self.room(proofs.clone(), records, record, |book| {
                        let shared = request.shared.as_ref();
                        shared.map_or(Ok(()), |shared| book.check_shared(shared, amount))?;
                        Ok(amount)
                    })
                });
            match rooms {
                Ok(rooms) => {
                    let reservation = Record {
                        id: random::record_id(record.created_at)?,
                        body: Body::Reservation(Reservation {
                            server: record.id.clone(),
                            amount: amount.less(beyond(record)),
                            spent: None,
                        }),
                        ..record.clone()
                    };
                    records.sound.extend([record.clone(), reservation.clone()]);
                    fit.reservations.push(reservation);
                    (fit.count, fit.most, fit.rooms) = (fit.count + 1, together, rooms);
                }
                Err(why) if matches!(why.cause, Cause::CapReached | Cause::QuotaFull) => {
                    fit.why_not_all = Some(why);
                    break;
                }
                Err(why) => return Err(why),
            }
        }
        match fit.why_not_all {
            Some(why) if fit.count < at_least(size) => Err(if fit.count == 0 {
                why
            } else {
                let have = if fit.count == 1 { "has" } else { "have" };
                Refusal::new(
                    why.cause,
                    format!(
                        "Only {} of {} {have} room, so none was started. With one more: {}",
                        fit.count,
                        count(wanted.len(), "server"),
                        why.message
                    ),
                    format!(
                        "Ask for fewer, or say that {} will do. {}",
                        fit.count, why.fix
                    ),
                )
            }),
            _ => Ok(fit),
        }
    }

    /// Sets the money for the whole time aside, before the provider is asked. The caps are asked in the same
    /// change that writes it down, so another start sees either both or none. The same holds for the
    /// request key: when it has servers already, this returns those and writes nothing. That comes before
    /// every limit, because a repeat starts nothing and takes no money.
    fn reserve(
        &self,
        wanted: &[Record],
        size: Option<Size>,
        request: &Request,
    ) -> Result<Reserved, Refusal> {
        self.store.write(|write| {
            let mut records = write.list(false)?;
            let first = key::holders_of(&records, &wanted[0]);
            if let Some(one) = first.first() {
                key::same_request(one, &wanted[0])?;
                return Ok(Reserved::Before(
                    first.iter().map(|one| one.id.clone()).collect(),
                ));
            }
            let fit = self.fit(self.home.proofs()?, &mut records, wanted, size, request)?;
            for record in wanted[..fit.count].iter().chain(&fit.reservations) {
                write.put(record)?;
            }
            if let (Some(sends), [record]) = (&request.sends, &wanted[..fit.count]) {
                let saves = SavesCost {
                    most: beyond(record),
                    ..SavesCost::default()
                };
                write.put_saves_sent(&record.id, &sends.job, saves)?;
            }
            Ok(Reserved::New(fit))
        })
    }

    /// Runs the starts of all of them side by side. Once too few are left that could still come up, the others
    /// are told to stop, because each of them costs money for nothing from then on.
    async fn run_all(
        &self,
        wanted: Vec<Record>,
        at_least: usize,
        fit: Fit,
        stop: &Stop,
    ) -> Result<StartedGroup, Refusal> {
        let (all, halt) = (wanted.len(), Halt::by(stop));
        let failed = RefCell::new(Vec::new());
        let one = |record: Record| {
            let (halt, failed) = (&halt, &failed);
            async move {
                let (id, name) = (record.id.clone(), record.name.clone());
                match self.run(record, halt).await {
                    Ok(record) => Some(record),
                    Err(why) => {
                        let mut failed = failed.borrow_mut();
                        failed.push(NotStarted { id, name, why });
                        if all - failed.len() < at_least {
                            halt.ask();
                        }
                        None
                    }
                }
            }
        };
        let servers = together(wanted.into_iter().map(one).collect()).await;
        let servers: Vec<_> = servers.into_iter().flatten().collect();
        let mut failed = failed.into_inner();
        let is_enough = servers.len() >= at_least && !stop.is_asked();
        if !failed.is_empty() && !is_enough {
            if all == 1 {
                return Err(failed.remove(0).why);
            }
            let is_told = stop.is_asked();
            return Err(self.end_all(servers, failed, at_least, is_told).await);
        }
        let most = servers.iter().map(most).collect::<Result<Vec<_>, _>>()?;
        Ok(StartedGroup {
            most: Some(sum(most.into_iter())?),
            servers,
            failed,
            why_not_all: fit.why_not_all,
            is_reused: false,
            rooms: fit.rooms,
        })
    }

    /// Ends what came up of a group that is not to stay, and says what is left of all of it.
    async fn end_all(
        &self,
        mut servers: Vec<Record>,
        failed: Vec<NotStarted>,
        at_least: usize,
        is_told: bool,
    ) -> Refusal {
        let (came_up, all) = (servers.len(), servers.len() + failed.len());
        let mut ids: Vec<_> = servers.iter().map(|one| one.id.clone()).collect();
        let ends = together(servers.iter_mut().map(|one| self.finish(one)).collect()).await;
        let not_ended = ends.into_iter().find_map(Result::err);
        ids.extend(failed.iter().map(|one| one.id.clone()));
        // Its record says best whether something of a server can be left, whatever went wrong.
        let may_run = |id: &RecordId| !matches!(self.store.get(id), Ok(Some(Row::Sound(its))) if !its.is_open());
        ids.retain(may_run);
        let first = failed.into_iter().next().map(|one| one.why);
        let (cause, mut says, fix) = match first.filter(|_| !is_told) {
            None => (
                Cause::Stopped,
                "It was told to stop".to_owned(),
                "Ask again when you need the servers".to_owned(),
            ),
            Some(why) => (
                why.cause,
                format!(
                    "Only {came_up} of {} came up, and at least {at_least} had to. {}",
                    count(all, "server"),
                    why.message
                ),
                why.fix,
            ),
        };
        if ids.is_empty() {
            says += &format!(". All {all} were ended, and nothing of them is left");
            return Refusal::new(cause, says, fix);
        }
        let left: Vec<_> = ids.iter().map(RecordId::as_str).collect();
        let why = not_ended.map_or_else(String::new, |why| format!(" ({})", why.message));
        says += &format!(
            ". Of these nobody knows that they are gone, so they may still run and cost money: {}{why}",
            left.join(", ")
        );
        let fix = format!("End each of them now: anyrig down {}. {fix}", left[0]);
        Refusal::new(Cause::CannotTell, says, fix)
    }
}

/// What counts beside the reservation of a server.
fn beyond(record: &Record) -> Usd {
    let server = record.server();
    server.map_or(Usd::ZERO, |its| its.beside.copied_beyond())
}

/// Lets go of locks for IDs that were never written down. Nobody has seen them and nobody else can hold their
/// locks, and a program that asks again and again while there is no room would leave the files each time.
fn forget(locks: Vec<(PathBuf, Lock)>) -> Result<(), Refusal> {
    for (path, lock) in locks {
        drop(lock);
        files::remove(&path)?;
    }
    Ok(())
}
