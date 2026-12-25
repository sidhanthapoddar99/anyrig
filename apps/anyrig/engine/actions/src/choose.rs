//! Where a job should run, over every account at once, with the reason and the next best. It only looks: a start
//! after it goes the way of every start, with a price from the provider and with the caps.

mod allowance;
mod credits;
mod gather;
mod nearer;
mod source;
mod told;

use anyrig_catalog::{
    choosing::{Allowed, By, Job, Named, choose as decide, none_fits, says},
    need::Need,
};
use anyrig_config::Config;
use anyrig_lifecycle::{SHORTEST, Size};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    words::plain,
};
use jiff::SignedDuration;

pub(crate) use told::quoted;
pub use told::{Account, Alternative, Chosen, LeftOut, Machine, OwnServer, Skipped};

use crate::{
    Engine, Providers,
    lists::{ANY, Asking},
    project,
    start::{Wanted, ended_meanwhile, usual_time},
};

/// What a job needs, as far as somebody said it.
#[derive(Clone, Debug)]
pub struct Wish {
    pub need: Option<Need>,
    pub server_type: Option<String>,
    /// Without a name it is the default account, when the config has one. The word `any` means all of them.
    pub account: Option<String>,
    /// Without a name each account's own region. The word `any` means every one that is on.
    pub region: Option<String>,
    pub near: Option<String>,
    pub capacity: Allowed,
    pub time: Option<SignedDuration>,
    pub traffic_out_gib: Option<u64>,
    /// One more limit beside the caps.
    pub max_usd: Option<Usd>,
    pub key: Option<String>,
    /// How many servers of one kind start together. Without it one starts alone.
    pub size: Option<Size>,
    pub asking: Asking,
    /// The image or snapshot that it starts from. Only where that lies can the job run.
    pub from: Option<RecordId>,
    /// What else the start is asked for, as options behind each command that is shown.
    pub more: String,
}

impl Wish {
    /// The account that has to pay, and who said so.
    fn named(&self, config: &Config) -> Option<Named> {
        let name = |account: &String, by| Named {
            account: account.clone(),
            by,
        };
        match &self.account {
            Some(account) if account == ANY => None,
            Some(account) => Some(name(account, By::Request)),
            // Who pays never changes by itself, so the default account keeps its meaning.
            None => {
                let its = config.defaults.account.as_ref();
                its.map(|account| name(account, By::Config))
            }
        }
    }
}

/// The best place for this job: the one way from a need to a type, for a start as for a look. It writes nothing but what the providers say of their types and regions.
pub fn choose(engine: &Engine, providers: Providers, wish: &Wish) -> Result<Chosen, Refusal> {
    let config = &engine.config;
    if wish.need.is_none() && wish.server_type.is_none() {
        return Err(Refusal::new(
            Cause::Usage,
            "Nobody said what the job needs",
            "Say it with --need cpus=8,mem=32G, or name a type with --type",
        ));
    }
    let time = wish.time.unwrap_or_else(|| usual_time(config));
    if time < SHORTEST {
        return Err(Refusal::new(
            Cause::Usage,
            format!("A server is rented for an hour at least, and this asks for {time:#}"),
            "Ask for an hour or more. A server can be ended sooner at any time",
        ));
    }
    if let Some(server) = gather::holder(engine, wish)? {
        return Ok(server);
    }
    let from = source::Origin::of(engine, wish)?;
    let wish = &from
        .as_ref()
        .map_or_else(|| wish.clone(), |its| its.limits(wish));
    let start = engine.now();
    let end = start
        .checked_add(time)
        .map_err(|_| Refusal::new(Cause::Usage, "That time is too long", "Give fewer hours"))?;
    let job = Job {
        need: wish.need.clone().unwrap_or_default(),
        server_type: wish.server_type.clone(),
        account: wish.named(config),
        capacity: wish.capacity,
        is_near: wish.near.is_some(),
        start,
        end,
        servers: wish.size.map_or(1, |size| size.count),
        at_least: wish.size.map_or(1, |size| size.at_least),
        traffic_out_gib: wish.traffic_out_gib,
        from: from.as_ref().map(|from| from.source.clone()),
    };
    if let Some(named) = &job.account {
        let account = config.accounts.get(&named.account);
        let account = account.ok_or_else(|| crate::types::no_account(config, &named.account))?;
        project::may_pay(config, &named.account, account).map_err(|wrong| wrong.refusal)?;
    }
    let found = gather::gather(engine, providers, wish, &job, from.as_ref())?;
    match decide(&job, &found.world) {
        Ok(choice) => {
            let reason = says(&choice, &job, &found.world);
            let option = from.as_ref().map_or("", |from| from.option.as_str());
            Ok(Chosen::of(choice, reason, found, wish, time, option).beside(config))
        }
        Err(none) => {
            let refusal = none_fits(&none, &job, &found.world);
            let refusal = found.nearer.unwrap_or_default().or(refusal, &none);
            Err(engine.with_leftovers(refusal))
        }
    }
}

impl Chosen {
    /// Puts the choice into the request. What a person named stays, because only that was looked at. The start is
    /// refused when it could cost more than what was seen here, so a price that rose is asked for again. Where the
    /// request key has a server, nothing new may start at all, because nobody chose a place for it.
    pub fn put_into(&self, wanted: &mut Wanted) {
        let machine = &self.machine;
        wanted.account.clone_from(&machine.account);
        wanted.region.clone_from(&machine.region);
        wanted.server_type.clone_from(&machine.server_type);
        if let Some(capacity) = machine.capacity {
            wanted.capacity = capacity;
        }
        let sets_aside = if self.has_server() {
            Some(Usd::ZERO)
        } else {
            self.sets_aside
        };
        if let Some(sets_aside) = sets_aside {
            let most = wanted
                .max_usd
                .map_or(sets_aside, |most| most.min(sets_aside));
            wanted.max_usd = Some(most);
        }
    }

    /// Keeps the reason beside the server, for whoever asks later why it ran there. A server that ran already
    /// keeps the reason it has. The servers run by then, so what went wrong here is only told and takes the answer
    /// about them away from nobody.
    pub fn keep(&self, engine: &Engine, started: &[Record], is_reused: bool) -> Option<String> {
        if is_reused || self.has_server() {
            return None;
        }
        let now = engine.now();
        let kept = engine.store.write(|change| {
            let mut servers = started.iter();
            servers.try_for_each(|one| change.put_choice(&one.id, &self.reason, now))
        });
        let why = kept.err()?.message;
        Some(format!("Why it runs there was not kept: {}", plain(&why)))
    }

    /// Why a start after this choice failed, with the next best where the provider surely started nothing. It is
    /// only named, because the person said yes to one price and one account. `limit` is the one that they gave.
    pub fn failed(&self, engine: &Engine, why: Refusal, limit: Option<Usd>) -> Refusal {
        if self.has_server() {
            return ended_meanwhile(why);
        }
        let is_ours = self
            .sets_aside
            .filter(|its| limit.is_none_or(|limit| *its < limit));
        let has_risen = why.cause == Cause::CapReached && is_ours.is_some();
        if !has_risen && !is_nothing_there(why.cause) {
            return engine.with_leftovers(why);
        }
        // What the list said is not true any more, so the next choice asks again. When this note is not kept, the
        // list is read again once it is old, and until then a start is refused as this one was.
        let _ = gather::forget(engine, &self.machine, &why);
        let next = self.next.as_ref();
        let next = next.and_then(|next| Some((&next.says, next.command.as_ref()?)));
        if has_risen {
            return Refusal {
                fix: format!(
                    "{}. The price may have risen since the place was chosen, so ask again to have it chosen anew",
                    why.fix
                ),
                ..why
            };
        }
        let Some((says, command)) = next else {
            return why;
        };
        Refusal {
            fix: format!("Nothing was started. The next best is {says}: {command}"),
            ..why
        }
    }
}

/// Whether the provider surely started nothing. After every other refusal a server may exist, and that one has
/// to be settled first.
const fn is_nothing_there(cause: Cause) -> bool {
    matches!(
        cause,
        Cause::NoCapacity
            | Cause::QuotaFull
            | Cause::WrongRegion
            | Cause::NotAllowed
            | Cause::NotSetUp
    )
}
