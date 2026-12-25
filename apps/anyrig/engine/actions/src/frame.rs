//! What a person agreed to once, so that servers may start later without a question: the next one of a job, those of a
//! fleet, those that a pool keeps ready, and the one of a model.
//!
//! Nothing here starts more than what was agreed to. Each time the config is read again, the place is chosen by the
//! prices, the caps and the quotas of that moment, and only among the logins that somebody said yes to.

use std::path::Path;

use anyrig_catalog::need::Need;
use anyrig_config::{Config, Place};
use anyrig_lifecycle::{Request, Size, StartedAny, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    server::Sends,
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    ANY, Asking, Engine, Login,
    choose::{Kind, Pays, Wish, choose_apart},
    start::{How, Wanted, unseen},
};

/// So many starts in a row may fail before nobody tries again without a person.
pub const MOST_FAILED: u32 = 3;

/// How long it waits after a start that gave no server. After the second in a row it is twice as long.
const PAUSE: SignedDuration = SignedDuration::from_mins(10);
/// How long it waits when nobody could say whether a server can start.
const SOON: SignedDuration = SignedDuration::from_mins(1);

/// How the last starts went, so that nobody asks a provider again and again for what it does not have.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Tries {
    /// When to try again after there was none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub next_try: Option<Timestamp>,
    /// How many starts in a row gave no server that could be used.
    #[serde(default)]
    pub failed: u32,
    /// Where those were tried, so that the next one is tried elsewhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_there: Vec<Kind>,
}

impl Tries {
    /// Whether it is too soon for the next one.
    pub fn waits(&self, now: Timestamp) -> bool {
        self.next_try.is_some_and(|at| at > now)
    }

    /// Whether so many failed in a row that nobody tries again without a person.
    pub const fn are_over(&self) -> bool {
        self.failed >= MOST_FAILED
    }

    /// One more gave no server.
    pub fn failed(&mut self, there: Option<Kind>, now: Timestamp) {
        self.failed += 1;
        self.not_there.extend(there);
        self.next_try = now
            .checked_add(PAUSE * i32::try_from(self.failed).unwrap_or(1))
            .ok();
    }

    /// Nobody could say anything about it, so it counts as none and is asked again soon.
    pub fn again_soon(&mut self, now: Timestamp) {
        self.next_try = now.checked_add(SOON).ok();
    }

    /// One worked.
    pub fn worked(&mut self) {
        *self = Self::default();
    }
}

/// Where a person said that servers may run. Each one is chosen inside of it when it is needed, by the prices, the caps
/// and the quotas of that moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Frame {
    /// Such as `cpus=8,mem=32G`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_type: Option<String>,
    /// A region, or `any`. Nothing for each account's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<String>,
    /// The logins that may pay. Every other one needs a new yes, also when it stands in the config by now.
    pub pays: Vec<Pays>,
    /// Whether the person named the account. Only then it may be one of strangers' machines without a word in the
    /// project file.
    #[serde(default)]
    pub is_named: bool,
    /// The most that an hour of one server may cost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most_per_hour: Option<Usd>,
}

/// What a server is started for, in the words of a refusal.
#[derive(Clone, Copy, Debug)]
pub struct Whose<'w> {
    /// Such as `job rec_01…`.
    pub what: &'w str,
    /// The command that gives it up.
    pub stop: &'w str,
}

/// What the next start asks for inside of a frame.
#[derive(Clone, Copy, Debug)]
pub struct Next<'n> {
    pub time: SignedDuration,
    pub max_usd: Option<Usd>,
    pub paid: How,
    pub size: Option<Size>,
    pub traffic_out_gib: Option<u64>,
    pub sends: &'n [Sends],
    pub from: Option<&'n RecordId>,
    /// The machines that a start did not get lately.
    pub but: &'n [Kind],
}

impl Frame {
    pub fn of(wish: &Wish, pays: Vec<Pays>) -> Self {
        Self {
            need: wish.need.as_ref().map(Need::written),
            server_type: wish.server_type.clone(),
            region: wish.region.clone(),
            near: wish.near.clone(),
            pays,
            is_named: wish.account.as_ref().is_some_and(|name| name != ANY),
            most_per_hour: None,
        }
    }

    fn need(&self) -> Result<Option<Need>, Refusal> {
        let need = self.need.as_ref().map(|text| text.parse());
        let need = need.transpose();
        need.map_err(|why| {
            Refusal::internal(format!("What a server needs cannot be read again: {why}"))
        })
    }

    /// Who may pay, in the word of a choice. Without any of these logins in the config nobody can, and that is no word
    /// of a provider that it has none.
    fn whom(&self, engine: &Engine, whose: Whose<'_>) -> Result<String, Refusal> {
        let names = self.pays.iter().map(|pays| name_of(engine, whose, pays));
        let first = names.reduce(Result::or);
        let first = first.unwrap_or_else(|| {
            Err(Refusal::internal(format!(
                "Nobody may pay for {}",
                whose.what
            )))
        })?;
        Ok(if self.is_named { first } else { ANY.to_owned() })
    }

    /// The best place inside of it now, and why it is that one. `engine` is under the config of now.
    pub async fn place(
        &self,
        engine: &Engine,
        whose: Whose<'_>,
        next: Next<'_>,
    ) -> Result<(Kind, String), Refusal> {
        let mut wish = Wish {
            need: self.need()?,
            server_type: self.server_type.clone(),
            account: Some(self.whom(engine, whose)?),
            region: self.region.clone(),
            near: self.near.clone(),
            capacity: next.paid.allowed(),
            time: Some(next.time),
            traffic_out_gib: next.traffic_out_gib,
            sends: next.sends.to_vec(),
            among: Some(self.pays.clone()),
            but: next.but.to_vec(),
            max_usd: next.max_usd,
            key: None,
            size: next.size,
            // The price has to be the one of now.
            asking: Asking::Now,
            from: next.from.cloned(),
            more: String::new(),
        };
        let providers = engine.providers();
        let again = || engine.under(engine.config.clone());
        let mut chosen = choose_apart(again()?, providers, wish.clone()).await;
        if chosen.is_err() && !wish.but.is_empty() {
            // Nothing else is left, so the first place is as good as before.
            wish.but.clear();
            chosen = choose_apart(again()?, providers, wish).await;
        }
        let chosen = chosen?;
        let paid = chosen.how().unwrap_or(next.paid);
        let machine = chosen.machine;
        let account = machine.account.as_ref();
        let account = account.and_then(|name| engine.config.accounts.get(name));
        let (Some(account), Some(region), Some(server_type)) =
            (account, machine.region, machine.server_type)
        else {
            return Err(Refusal::internal(
                "The choice has no account, region or type",
            ));
        };
        let what = Kind {
            pays: Pays {
                provider: account.provider.clone(),
                profile: account.profile.clone(),
            },
            region,
            server_type,
            paid,
        };
        Ok((what, chosen.reason))
    }
}

/// The name that this login has in the config now.
fn name_of(engine: &Engine, whose: Whose<'_>, pays: &Pays) -> Result<String, Refusal> {
    let account = engine.config.account_of(&pays.provider, &pays.profile);
    let (account, _) = account.ok_or_else(|| {
        Refusal::new(
            Cause::Config,
            format!(
                "config.toml has no account any more with the login that {} was started with, so no other server \
                 starts for it",
                whose.what
            ),
            format!("Put the account back, or give it up: {}", whose.stop),
        )
    })?;
    Ok(account.to_owned())
}

/// The engine under the config as it stands now, with the project file that was in force when somebody agreed. Whoever
/// lowered a cap or took a right away meanwhile is heard.
pub fn under_now(
    engine: &Engine,
    whose: Whose<'_>,
    project_file: Option<&str>,
) -> Result<Engine, Refusal> {
    let names = engine.names();
    let config = Config::read(&engine.home.config(), names)?;
    // The folder of that file and nothing above it, because this program stands in another one now.
    let folder = project_file.map(Path::new).and_then(Path::parent);
    let place = folder.map(|folder| Place::at(folder.to_owned(), Some(folder.to_owned())));
    let config = config.in_project(place.as_ref(), names)?;
    if let Some(file) = project_file
        && config.project.is_none()
    {
        return Err(Refusal::new(
            Cause::Project,
            format!(
                "The project file that {} was started under is gone, so no other server starts for it",
                whose.what
            ),
            format!("Put it back at {file}"),
        ));
    }
    engine.under(config)
}

/// The request for a server of this kind, by the way that every request goes, so that whoever took a right away from
/// this account or this project meanwhile is heard. `engine` is under the config of now.
pub fn request(
    engine: &Engine,
    whose: Whose<'_>,
    what: &Kind,
    wanted: Wanted,
) -> Result<Request, Refusal> {
    let wanted = Wanted {
        account: Some(name_of(engine, whose, &what.pays)?),
        server_type: Some(what.server_type.clone()),
        region: Some(what.region.clone()),
        how: what.paid,
        ..wanted
    };
    let request = wanted.request(&engine.config);
    Ok(request.map_err(|wrong| wrong.refusal)?.1)
}

/// Compares the records with what the provider of this login says, before money is spent there.
pub async fn look_there(engine: &Engine, pays: &Pays) -> Result<(), Refusal> {
    let login = Login {
        provider: &pays.provider,
        profile: &pays.profile,
    };
    engine.look_first(login).await.map(drop)
}

/// Starts it, and keeps the reason beside each server for whoever asks later why it ran there.
pub async fn start(
    engine: &Engine,
    what: &Kind,
    request: &Request,
    size: Option<Size>,
    reason: Option<&str>,
    stop: &Stop,
) -> Result<StartedAny, Refusal> {
    let provider = engine.provider(&what.pays.provider, &what.pays.profile)?;
    let life = engine.life(&*provider);
    let started = unseen(&life, request, size, what.paid, stop).await?;
    if let Some(reason) = reason
        && !started.started.is_reused
    {
        // It is only told, so the servers stay also when it cannot be kept.
        let _ = engine.store.write(|change| {
            let mut servers = started.started.servers.iter();
            servers.try_for_each(|one| change.put_choice(&one.id, reason, engine.now()))
        });
    }
    Ok(started)
}

/// Whether the provider said that it starts none, or none that can be used. After every other refusal nobody knows, or
/// the reason is on this computer.
pub const fn is_a_no(cause: Cause) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A computer that is offline for an hour has asked for nothing, and nothing may end for that.
    #[test]
    fn only_a_clear_no_counts_as_a_failed_start() {
        for cause in [Cause::Unreachable, Cause::CannotTell, Cause::RateLimited] {
            assert!(!is_a_no(cause), "{}", cause.name());
        }
        assert!(is_a_no(Cause::NoCapacity) && is_a_no(Cause::EndNotProved));
    }

    #[test]
    fn three_failed_starts_in_a_row_are_enough() {
        let now = Timestamp::UNIX_EPOCH;
        let after = |mins| now + SignedDuration::from_mins(mins);
        let mut tries = Tries::default();
        tries.failed(None, now);
        assert!(tries.waits(after(9)) && !tries.waits(after(10)));
        tries.failed(None, now);
        assert!(tries.waits(after(19)) && !tries.waits(after(20)));
        // Nobody could tell, and that is none of them.
        tries.again_soon(now);
        assert!(!tries.are_over() && !tries.waits(after(1)));
        tries.failed(None, now);
        assert!(tries.are_over());
        tries.worked();
        assert_eq!(tries, Tries::default());
    }
}
