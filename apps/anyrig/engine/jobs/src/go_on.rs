//! The next server of a job that lost its own. It starts under the most and the longest time that a person set
//! for all of them, and under every cap and quota, like any other server.
//!
//! - One server at a time: the one before is gone by its provider's word, and a request that may have started one is
//!   asked again with the same key, which gives that one back.
//! - An end that is due goes first. Before each start the records are compared with what the providers say.
//! - Where a person left the place to anyrig, each next one is chosen anew, by the prices, the caps and the quotas of
//!   that moment, and only among the logins that they agreed to. It is written down before anybody is asked for it.
//! - After three starts in a row on which the job never ran it stops, because each of them can cost an hour.

use std::path::Path;

use anyrig_actions::{
    ANY, Asking, Engine, Login,
    choose::{Kind, Pays, Wish, choose_apart},
    start::{Wanted, unseen},
};
use anyrig_base::steps;
use anyrig_config::{Config, Place};
use anyrig_lifecycle::{Request, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    record::Record,
    words::count,
};
use jiff::SignedDuration;

use self::left::{InRoom, Left};
use crate::{
    job::{Job, JobState},
    plan::{Again, Frame, NextServer},
    ways::Jobs,
};

mod left;

/// How long it waits after a start that gave no server. After the second in a row it is twice as long.
const PAUSE: SignedDuration = SignedDuration::from_mins(10);
/// How long it waits when nobody could say whether a server can start.
const SOON: SignedDuration = SignedDuration::from_mins(1);
/// So many starts in a row may fail.
const MOST_FAILED: u32 = 3;

impl Jobs<'_> {
    /// Starts the next server and begins the job there, from its newest whole save. It is called again and again
    /// until that worked, and asking twice starts one server.
    pub(crate) async fn go_on(&self, job: &mut Job) -> Result<(), Refusal> {
        if job.is_to_stop {
            return self.stop_between(job).await;
        }
        let Some(again) = job.again.clone() else {
            job.state = JobState::Lost;
            return self.close(job).await;
        };
        if again.next_try.is_some_and(|at| at > self.now()) {
            return Ok(());
        }
        let account = &again.account;
        let looked = self.engine.look_first(Login {
            provider: &account.provider,
            profile: &account.profile,
        });
        let is_known = looked.await;
        if again.frame.is_none() {
            // It is the only place. Where others will do, one of them may answer.
            is_known.clone()?;
        }
        let started = match self.what_is_next(job, &again).await {
            Ok(Next::Server(next)) => {
                steps::reached("job.next-recorded");
                self.start_next(job, &again, &next, is_known.is_ok()).await
            }
            Ok(Next::No(state, why)) => {
                job.state = state;
                job.why = Some(why);
                return self.close(job).await;
            }
            Err(why) => Err(why),
        };
        match started {
            Ok(record) => {
                job.server = Some(record.id.clone());
                job.state = JobState::Starting;
                job.why = None;
                self.change(job, |again| (again.next, again.next_try) = (None, None))?;
                steps::reached("job.next-started");
                self.set_up(job, &record).await
            }
            // While one is open for it, the job goes on there.
            Err(why) if why.cause == Cause::CapReached && !self.count_next(job)? => {
                job.state = JobState::OutOfMoney;
                job.why = Some(why.message);
                self.change(job, |again| again.next = None)?;
                self.close(job).await
            }
            Err(why) => self.gave_none(job, why).await,
        }
    }

    /// Asks for the next server the way that a program asks for one: with the config, the project, the caps and the
    /// quotas as they stand now.
    async fn start_next(
        &self,
        job: &Job,
        again: &Again,
        next: &NextServer,
        is_known: bool,
    ) -> Result<Record, Refusal> {
        let engine = self.engine.under(self.config_of(again)?)?;
        let mut request = request(&engine, job, again, next)?;
        request.sends = self.next_sends(job, next.time)?;
        let pays = &next.what.pays;
        let first = &again.account;
        if !is_known || !pays.is(&first.provider, &first.profile) {
            // What runs at this login has to be known before money is spent there.
            let looked = engine.look_first(Login {
                provider: &pays.provider,
                profile: &pays.profile,
            });
            looked.await?;
        }
        self.can_go_back(job, (&pays.provider, &next.what.region))
            .await?;
        let provider = engine.provider(&pays.provider, &pays.profile)?;
        let life = engine.life(&*provider);
        let started = unseen(&life, &request, None, next.what.paid, &Stop::default()).await?;
        let first = started.started.servers.into_iter().next();
        let first = first.ok_or_else(|| Refusal::internal("A start gave no server"))?;
        if let Some(reason) = &next.reason {
            // It is only told, so the server stays also when it cannot be kept.
            let store = &engine.store;
            let _ = store.write(|change| change.put_choice(&first.id, reason, engine.now()));
        }
        Ok(first)
    }

    /// What follows from a start that gave no server. One that may be running is asked for again with the same key.
    /// Once it is sure that none runs, the next try may ask for something else.
    async fn gave_none(&self, job: &mut Job, why: Refusal) -> Result<(), Refusal> {
        let had = job.before.len();
        let is_open = self.count_next(job)?;
        let was_paid = job.before.len() > had;
        if is_open || !(was_paid || is_a_no(why.cause)) {
            let at = self.now() + SOON;
            self.change(job, |again| again.next_try = Some(at))?;
            return Err(why);
        }
        let failed = job.again.as_ref().map_or(0, |again| again.failed) + 1;
        let at = self.now() + PAUSE * i32::try_from(failed).unwrap_or(1);
        self.change(job, |again| {
            again.failed = failed;
            again
                .not_there
                .extend(again.next.take().map(|next| next.what));
            again.next_try = Some(at);
        })?;
        if self.gives_up(job, &why.message).await? {
            return Ok(());
        }
        Err(why)
    }

    /// Closes the job once too many starts in a row gave no server on which it ran. What it saved stays.
    pub(crate) async fn gives_up(&self, job: &mut Job, why: &str) -> Result<bool, Refusal> {
        let failed = job.again.as_ref().map_or(0, |again| again.failed);
        if failed < MOST_FAILED {
            return Ok(false);
        }
        job.state = JobState::NoServer;
        job.why = Some(format!(
            "{} in a row gave none on which it ran, so no other one is tried. The last time: {}",
            count(failed as usize, "start"),
            why.trim_end_matches('.')
        ));
        self.close(job).await?;
        Ok(true)
    }

    /// The next server, written down before it is asked for.
    async fn what_is_next(&self, job: &mut Job, again: &Again) -> Result<Next, Refusal> {
        if let Some(next) = &again.next {
            // While a server is open for it, asking for something else could start a second one.
            if self.settle_next(job).await? {
                return Ok(Next::Server(next.clone()));
            }
            self.change(job, |again| again.next = None)?;
        }
        // Money and time are counted anew for each try, because the one before may have cost both.
        let room = match self.what_is_left(job, again)? {
            Left::Room(room) => room,
            Left::No(state, why) => return Ok(Next::No(state, why)),
        };
        let next = self.place_for(job, again, room).await?;
        self.change(job, |again| again.next = Some(next.clone()))?;
        Ok(Next::Server(next))
    }

    /// Where the next server runs: at the one place that somebody named, or the best one inside of what they left open.
    async fn place_for(
        &self,
        job: &Job,
        again: &Again,
        room: InRoom,
    ) -> Result<NextServer, Refusal> {
        let InRoom {
            time,
            max_usd,
            paid,
        } = room;
        let Some(frame) = &again.frame else {
            let account = &again.account;
            return Ok(NextServer {
                time,
                max_usd,
                what: Kind {
                    pays: Pays {
                        provider: account.provider.clone(),
                        profile: account.profile.clone(),
                    },
                    region: again.region.clone(),
                    server_type: again.server_type.clone(),
                    paid,
                },
                reason: None,
            });
        };
        let engine = self.engine.under(self.config_of(again)?)?;
        let accounts = engine.config.accounts.clone();
        let sends = self.next_sends(job, time)?;
        let mut wish = Wish {
            need: frame.need()?,
            server_type: frame.server_type.clone(),
            account: Some(whom(&engine, job, frame)?),
            region: frame.region.clone(),
            near: frame.near.clone(),
            capacity: paid.allowed(),
            time: Some(time),
            traffic_out_gib: again.traffic_out_gib,
            sends: sends.map(|its| its.to).unwrap_or_default(),
            among: Some(frame.pays.clone()),
            but: again.not_there.clone(),
            max_usd: Some(max_usd),
            key: None,
            size: None,
            // The price has to be the one of now.
            asking: Asking::Now,
            from: again.from.clone(),
            more: String::new(),
        };
        let providers = engine.providers();
        let mut chosen = choose_apart(engine, providers, wish.clone()).await;
        if chosen.is_err() && !wish.but.is_empty() {
            // Nothing else is left, so the first place is as good as before.
            wish.but.clear();
            let engine = self.engine.under(self.config_of(again)?)?;
            chosen = choose_apart(engine, providers, wish).await;
        }
        let chosen = chosen?;
        let paid = chosen.how().unwrap_or(paid);
        let machine = chosen.machine;
        let account = machine.account.and_then(|name| accounts.get(&name));
        let (Some(account), Some(region), Some(server_type)) =
            (account, machine.region, machine.server_type)
        else {
            return Err(Refusal::internal(
                "The choice has no account, region or type",
            ));
        };
        Ok(NextServer {
            time,
            max_usd,
            what: Kind {
                pays: Pays {
                    provider: account.provider.clone(),
                    profile: account.profile.clone(),
                },
                region,
                server_type,
                paid,
            },
            reason: Some(chosen.reason),
        })
    }

    /// Settles what the last request for a next server came to, and says whether a server is open for it. One
    /// whose start stopped halfway is ended here.
    async fn settle_next(&self, job: &mut Job) -> Result<bool, Refusal> {
        for record in self.asked_for(job)?.iter().filter(|one| one.is_open()) {
            let provider = self.provider_of(record)?;
            let life = self.engine.life(&*provider);
            life.recover_one(&record.id, self.engine.answer()).await?;
        }
        self.count_next(job)
    }

    /// The same by the records alone. A server that is gone before the job began on it joins the ones that the
    /// job lost, because it was paid for.
    pub(crate) fn count_next(&self, job: &mut Job) -> Result<bool, Refusal> {
        let all = self.asked_for(job)?;
        if all.iter().any(Record::is_open) {
            return Ok(true);
        }
        for record in all {
            let spent = self.most_spent(std::slice::from_ref(&record.id));
            // The job never began there.
            self.count_none(job, &record.id)?;
            // The provider said that this one never started.
            if spent != Ok(Usd::ZERO) {
                job.before.push(record.id);
            }
        }
        Ok(false)
    }

    /// The records of all servers that were asked for as the next one of the job. A record is written before the
    /// provider is asked, so without an open one nothing runs.
    pub(crate) fn asked_for(&self, job: &Job) -> Result<Vec<Record>, Refusal> {
        let key = key_of_next(job);
        let mut all = self.engine.store.list(false)?.sound;
        all.retain(|record| {
            let request = record.server().and_then(|server| server.request.as_ref());
            record.requester == self.engine.node && request.is_some_and(|its| its.key == key)
        });
        Ok(all)
    }

    fn change(&self, job: &mut Job, change: impl FnOnce(&mut Again)) -> Result<(), Refusal> {
        if let Some(again) = &mut job.again {
            change(again);
        }
        self.keep(job)
    }

    /// The config as it stands now, with the job's project file. Whoever lowered a cap or took a right away
    /// meanwhile is heard.
    fn config_of(&self, again: &Again) -> Result<Config, Refusal> {
        let names = self.engine.names();
        let config = Config::read(&self.engine.home.config(), names)?;
        // The folder of that file and nothing above it, because this program stands in another one now.
        let folder = again.project_file.as_deref().map(Path::new);
        let folder = folder.and_then(Path::parent).map(Path::to_owned);
        let place = folder.map(|folder| Place::at(folder.clone(), Some(folder)));
        let config = config.in_project(place.as_ref(), names)?;
        if again.project_file.is_some() && config.project.is_none() {
            return Err(Refusal::new(
                Cause::Project,
                "The project file that this job was started under is gone, so no other server starts for it",
                format!(
                    "Put it back at {}",
                    again.project_file.as_deref().unwrap_or_default()
                ),
            ));
        }
        Ok(config)
    }
}

/// What comes after a server that is gone.
enum Next {
    Server(NextServer),
    No(JobState, String),
}

/// Who may pay, in the word of a choice. Without any of these logins in the config nobody can, and that is no word of a
/// provider that it has none.
fn whom(engine: &Engine, job: &Job, frame: &Frame) -> Result<String, Refusal> {
    let names = frame.pays.iter().map(|pays| name_of(engine, job, pays));
    let first = names.reduce(Result::or);
    let first = first.unwrap_or_else(|| Err(Refusal::internal("Nobody may pay for the job")))?;
    Ok(if frame.is_named {
        first
    } else {
        ANY.to_owned()
    })
}

/// The name that this login has in the config now.
fn name_of(engine: &Engine, job: &Job, pays: &Pays) -> Result<String, Refusal> {
    let account = engine.config.account_of(&pays.provider, &pays.profile);
    let (account, _) = account.ok_or_else(|| {
        Refusal::new(
            Cause::Config,
            format!(
                "config.toml has no account any more with the login that job {} was started with, so no other server \
                 starts for it",
                job.id
            ),
            format!("Put the account back, or stop the job: anyrig jobs stop {}", job.id),
        )
    })?;
    Ok(account.to_owned())
}

/// The request, by the way that every request goes, so that whoever took a right away from this account or this project
/// meanwhile is heard.
fn request(
    engine: &Engine,
    job: &Job,
    again: &Again,
    next: &NextServer,
) -> Result<Request, Refusal> {
    let what = &next.what;
    let wanted = Wanted {
        account: Some(name_of(engine, job, &what.pays)?),
        server_type: Some(what.server_type.clone()),
        region: Some(what.region.clone()),
        how: what.paid,
        time: Some(next.time),
        traffic_out_gib: again.traffic_out_gib,
        max_usd: Some(next.max_usd),
        key: Some(key_of_next(job)),
        name: Some(again.name.clone()),
        description: Some(again.description.clone()),
        project: again.project.clone(),
        labels: again.labels.clone().into_iter().collect(),
        size: None,
        from: again.from.clone(),
    };
    let request = wanted.request(&engine.config);
    Ok(request.map_err(|wrong| wrong.refusal)?.1)
}

/// Whether the provider said that it starts none, or none that can be used. After every other refusal nobody knows, or
/// the reason is on this computer.
const fn is_a_no(cause: Cause) -> bool {
    matches!(
        cause,
        Cause::NoCapacity
            | Cause::QuotaFull
            | Cause::WrongRegion
            | Cause::NotAllowed
            | Cause::NotSetUp
            | Cause::NotHealthy
            | Cause::EndNotProved
    )
}

/// The key of the request for the next server, new for each one that the job had.
fn key_of_next(job: &Job) -> String {
    format!("{}-{}", job.id, job.before.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A computer that is offline for an hour has asked for nothing, and a job must not end for that.
    #[test]
    fn only_a_clear_no_counts_as_a_failed_start() {
        for cause in [Cause::Unreachable, Cause::CannotTell, Cause::RateLimited] {
            assert!(!is_a_no(cause), "{}", cause.name());
        }
        assert!(is_a_no(Cause::NoCapacity) && is_a_no(Cause::EndNotProved));
    }
}
