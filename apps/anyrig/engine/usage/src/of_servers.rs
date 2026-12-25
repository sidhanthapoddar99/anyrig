//! How busy the open servers are, out of what is kept.

mod subject;
mod words;

pub(crate) use subject::Subject;

use anyrig_base::{home::Home, lock::Lock};
use anyrig_caps::sum;
use anyrig_inventory::view::{RunView, Snapshot};
use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    look::{HourUse, Level, Look},
    money::Usd,
    sample::KEPT_FOR,
    words::price,
};
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::{
    hours::{Kept, hours},
    idle::{Use, Work, standing},
    seen::{Now, Samples},
    view::{HourView, HourWords, Idling, Is, ServerUse, ServersUse, percent},
};

/// Which servers, and how much of each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// Only this one, open or gone, with all that is known of it.
    pub server: Option<RecordId>,
    /// Only those that do nothing.
    pub idle: bool,
}

/// What a page draws of the past.
const DAY: SignedDuration = SignedDuration::from_hours(24);
/// The past that is read first. More is read only for a server that did nothing in all of it.
const NEAR: SignedDuration = SignedDuration::from_hours(25);

/// What the person set for watching.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Watching {
    pub(crate) on: bool,
    pub(crate) idle_minutes: u32,
}

impl Watching {
    /// Out of the settings that the snapshot shows, so that one read of the file decides both.
    pub(crate) fn of(snapshot: &Snapshot) -> Self {
        let value = |key: &str| {
            let mut fields = snapshot.settings.fields.iter();
            fields
                .find(|setting| setting.field.key == key)
                .map(|setting| &setting.value)
        };
        let minutes = value("usage.idle_minutes").and_then(Value::as_u64);
        Self {
            on: value("usage.watch")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            idle_minutes: minutes
                .and_then(|minutes| u32::try_from(minutes).ok())
                .unwrap_or(anyrig_config::Config::default().usage.idle_minutes),
        }
    }

    pub(crate) fn idle_for(self) -> SignedDuration {
        SignedDuration::from_mins(self.idle_minutes.into())
    }
}

/// How busy the open servers are, or one of them. It reads only what is kept, and opens no connection.
pub fn of_servers(home: &Home, snapshot: &Snapshot, asked: &Asked) -> Result<ServersUse, Refusal> {
    let store = Store::open(home)?;
    let watching = Watching::of(snapshot);
    let rented = snapshot.servers.iter().map(Subject::rented);
    let own = snapshot.own_servers.iter().filter_map(Subject::own);
    let is_asked = |one: &Subject<'_>| match &asked.server {
        Some(id) => one.id == id,
        None => one.open,
    };
    let mut servers = Vec::new();
    for one in rented.chain(own).filter(is_asked) {
        let reading = Reading {
            home,
            store: &store,
            snapshot,
            watching,
            of: &one,
        };
        servers.push(reading.shown(asked.server.is_some())?);
    }
    if asked.idle {
        servers.retain(|server| server.stands.is == Is::Idle);
    }
    servers.sort_by_key(|server| {
        let is_idle = server.stands.is == Is::Idle;
        let hour = server.price_per_hour.filter(|_| !server.is_own);
        (!is_idle, server.is_own, std::cmp::Reverse(hour))
    });
    let is_paid_for = |server: &&ServerUse| server.stands.is == Is::Idle && !server.is_own;
    let idle: Vec<_> = servers.iter().filter(is_paid_for).collect();
    let (dollars, idle_price) = together(snapshot, &idle)?;
    let hint = hint(&store, &servers, watching, asked)?;
    Ok(ServersUse {
        read_at: snapshot.read_at,
        watch: watching.on,
        idle_minutes: watching.idle_minutes,
        idle_per_hour: dollars,
        idle_price,
        servers,
        hint,
    })
}

/// The prices of these servers together. Those in dollars make one sum, and what is paid in units stands beside it,
/// because the two are never added. In front of the words stands that sum alone.
fn together(snapshot: &Snapshot, idle: &[&ServerUse]) -> Result<(Usd, Option<String>), Refusal> {
    let is_in_units = |one: &&&ServerUse| {
        let mut servers = snapshot.servers.iter();
        servers.any(|server| server.id == one.server && server.own_price.is_some())
    };
    let (units, dollars): (Vec<&&ServerUse>, Vec<&&ServerUse>) = idle.iter().partition(is_in_units);
    let mut words = Vec::new();
    let all = sum(dollars.iter().filter_map(|one| one.price_per_hour))?;
    if !dollars.is_empty() {
        words.push(price(all));
    }
    words.extend(units.into_iter().map(|one| one.price.clone()));
    Ok((all, (!words.is_empty()).then(|| words.join(" and "))))
}

/// What to say when there is no number yet, and how to get one.
fn hint(
    store: &Store,
    servers: &[ServerUse],
    watching: Watching,
    asked: &Asked,
) -> Result<Option<String>, Refusal> {
    if servers.is_empty() {
        return Ok(Some(if asked.idle {
            "No open server is known to be idle.".to_owned()
        } else {
            "No server is open.".to_owned()
        }));
    }
    if servers.iter().any(|server| server.looked_at.is_some()) || store.has_looks()? {
        return Ok(None);
    }
    // Where no look is possible, the reason stands with the server.
    if servers.iter().all(|server| !server.may_be_looked_at) {
        return Ok(None);
    }
    let how = "Take a look now: anyrig usage --look";
    Ok(Some(if watching.on {
        format!(
            "Nobody looked at a server yet. The background service looks every few minutes, and a command looks at \
             its own server. {how}"
        )
    } else {
        format!("Nobody looked at a server yet, and usage.watch is off in config.toml. {how}")
    }))
}

/// One server, and where everything about it is read from.
pub(crate) struct Reading<'a> {
    pub(crate) home: &'a Home,
    pub(crate) store: &'a Store,
    pub(crate) snapshot: &'a Snapshot,
    pub(crate) watching: Watching,
    pub(crate) of: &'a Subject<'a>,
}

impl Reading<'_> {
    /// How the server stands now, with the looks that say so.
    pub(crate) fn stands(&self) -> Result<(Vec<Look>, Use), Refusal> {
        let (looks, its) = self.seen()?;
        let its = match self.of.waits {
            Some((since, pool)) if !self.of.is_gone => Use::Waits {
                since,
                pool: pool.to_owned(),
            },
            _ => its,
        };
        Ok((looks, its))
    }

    /// The same as far as the looks and the work on it say it.
    fn seen(&self) -> Result<(Vec<Look>, Use), Refusal> {
        // Of one that anyrig lost sight of only the looks can say whether it does something.
        let work = self.work(|run| !run.may_still_run)?;
        let now = self.snapshot.read_at;
        let mut back = NEAR;
        loop {
            let from = now.checked_sub(back).unwrap_or(Timestamp::MIN);
            let looks = self.store.looks(self.of.id, from)?;
            let first = looks.first().map(|look| look.at);
            let its = standing(&looks, &work, self.watching.idle_for(), now);
            // It did nothing in all that was read, so it may have begun before.
            let began_earlier = matches!(&its, Use::Idle { since } if Some(*since) == first);
            if !began_earlier || back >= KEPT_FOR {
                return Ok((looks, self.unless_not_known(its)));
            }
            back = (back * 4).min(KEPT_FOR);
        }
    }

    /// What the looks alone cannot say of it.
    fn unless_not_known(&self, its: Use) -> Use {
        let not_known = |why: String| Use::NotKnown { why };
        if self.of.is_gone {
            return not_known("it is gone".to_owned());
        }
        let is_at_work = matches!(its, Use::Busy);
        if self.runs().any(|run| run.may_still_run) && !is_at_work {
            return not_known("a command that anyrig lost sight of may still run there".to_owned());
        }
        match &self.of.no_look {
            Some(why) if !is_at_work => not_known(why.clone()),
            _ => its,
        }
    }

    fn runs(&self) -> impl Iterator<Item = &RunView> {
        let runs = self.snapshot.runs.iter();
        runs.filter(|run| run.server == *self.of.id)
    }

    /// The commands and the copies of this server, also those with a bucket. One whose anyrig died is open until the
    /// next look closes it. Nobody follows it any more, so it counts as one that ended just now, and not as one that
    /// goes on.
    fn work(&self, is_meant: fn(&RunView) -> bool) -> Result<Vec<Work>, Refusal> {
        let copies = self.snapshot.copies.iter();
        let copies = copies.filter(|copy| copy.server == *self.of.id);
        let with_buckets = self.store.server_copies(Some(self.of.id))?;
        let with_buckets = with_buckets.iter();
        self.runs()
            .filter(|run| is_meant(run))
            .map(|run| (&run.id, run.started_at, run.ended_at))
            .chain(copies.map(|copy| (&copy.id, copy.started_at, copy.ended_at)))
            .chain(with_buckets.map(|copy| (&copy.id, copy.started_at, copy.ended_at)))
            .map(|(id, from, to)| {
                let goes_on = to.is_none() && Lock::is_held(&self.home.lock(id.as_str()))?;
                let to = to.or((!goes_on).then_some(self.snapshot.read_at));
                Ok(Work { from, to })
            })
            .collect()
    }

    /// The samples of its runs from that moment on.
    fn samples(&self, from: Timestamp) -> Result<Vec<Samples>, Refusal> {
        let sampled = self.runs().filter(|run| run.is_sampled);
        let its = sampled.filter(|run| run.ended_at.is_none_or(|end| end >= from));
        Samples::of_runs(self.store, its.map(|run| &run.id))
    }

    fn shown(&self, in_all: bool) -> Result<ServerUse, Refusal> {
        let (of, now) = (self.of, self.snapshot.read_at);
        let (looks, its) = self.stands()?;
        let day_ago = |time| now.checked_sub(time).unwrap_or(Timestamp::MIN);
        let samples = self.samples(day_ago(NEAR))?;
        let last = Now::of(&looks, &samples);
        let silence = self.store.silence(of.id)?;
        let silent_since = silence.as_ref().map(|its| its.since);
        let day = hours(
            &looks,
            &samples,
            &self.work(|_| true)?,
            self.watching.idle_for(),
        )?;
        let total = last.and_then(|its| its.memory).map(|its| its.total);
        let idle_for = match &its {
            Use::Idle { since } => Some(now.duration_since(*since)),
            Use::Busy | Use::Waits { .. } | Use::NotKnown { .. } => None,
        };
        let idle_in_all = in_all.then(|| self.idle_in_all()).transpose()?;
        let seen_gpu = last.and_then(|its| its.gpus).filter(|gpus| gpus.count > 0);
        Ok(ServerUse {
            server: of.id.clone(),
            name: of.name.to_owned(),
            project: of.project.cloned(),
            is_own: of.is_own,
            server_type: of.server_type.map(str::to_owned),
            price_per_hour: of.price_per_hour,
            price: of.price.clone(),
            open: of.open,
            stands: words::stands(&its, of, now),
            looked_at: last.map(|its| its.at),
            silent_since,
            silent_why: silence.map(|its| its.why),
            cpu_percent: last.and_then(|its| its.cpu).map(|cpu| percent(cpu.into())),
            cores: last.and_then(|its| its.cores),
            memory_used_bytes: last.and_then(|its| its.memory).map(|its| its.used),
            memory_total_bytes: total,
            disk_used_bytes: last.and_then(|its| its.disk).map(|its| its.used),
            disk_total_bytes: last.and_then(|its| its.disk).map(|its| its.total),
            gpus: last.and_then(|its| its.gpus).map(|gpus| gpus.count),
            gpu_percent: seen_gpu.map(|gpus| percent(gpus.busy.into())),
            gpu_memory_used_bytes: seen_gpu.map(|gpus| gpus.memory.used),
            gpu_memory_total_bytes: seen_gpu.map(|gpus| gpus.memory.total),
            received_bytes_per_second: last.and_then(|its| its.received),
            sent_bytes_per_second: last.and_then(|its| its.sent),
            words: words::words(last.as_ref(), now),
            idle_cost: idle_for.and_then(|time| of.cost(time)),
            idle_cost_words: idle_for.and_then(|time| of.cost_words(time)),
            idle_in_all,
            hours: day
                .iter()
                .filter(|one| one.hour >= day_ago(DAY))
                .map(|one| hour(one, total))
                .collect(),
            not_known: words::not_known(last.as_ref(), silent_since.is_some()),
            may_be_looked_at: of.no_look.is_none(),
        })
    }

    /// Everything that is kept of a server's idle time: the hours that were written down, and behind them what is
    /// still there of each moment.
    fn idle_in_all(&self) -> Result<Idling, Refusal> {
        let kept = Kept {
            store: self.store,
            server: self.of.id,
            work: &self.work(|_| true)?,
            idle_for: self.watching.idle_for(),
        };
        let sampled = self.runs().filter(|run| run.is_sampled);
        let all = kept.hours(Timestamp::MIN, sampled.map(|run| (&run.id, run.ended_at)))?;
        // While it waited in a pool it was not idle. The hour in which it was given out can be of both.
        let given = self.of.given_at.unwrap_or(Timestamp::MIN);
        let its = all.iter().filter(|one| one.hour >= given);
        let seconds: u64 = its.map(|one| u64::from(one.idle_seconds)).sum();
        let time = SignedDuration::from_secs(i64::try_from(seconds).unwrap_or(i64::MAX));
        Ok(Idling {
            seconds,
            cost: self.of.cost(time),
            cost_words: self.of.cost_words(time),
        })
    }
}

fn hour(one: &HourUse, memory: Option<u64>) -> HourView {
    let mean = |level: Option<Level>| level.map(|its| its.mean);
    let most = |level: Option<Level>| level.map(|its| percent(its.most));
    let share = |used: u64| {
        let share = u128::from(used) * 1000 / u128::from(memory.filter(|all| *all > 0)?);
        Some(u64::try_from(share).ok()?.min(1000))
    };
    let memory = one.memory.and_then(|its| share(its.mean));
    HourView {
        hour: one.hour,
        seconds_seen: one.seconds_seen,
        idle_seconds: one.idle_seconds,
        cpu_percent: mean(one.cpu).map(percent),
        cpu_highest_percent: most(one.cpu),
        memory_percent: memory.map(percent),
        gpu_percent: mean(one.gpu).map(percent),
        gpu_highest_percent: most(one.gpu),
        network_bytes_per_second: one.net.map(|its| its.mean),
        words: HourWords {
            cpu: words::share(mean(one.cpu)),
            memory: words::share(memory),
            gpu: words::share(mean(one.gpu)),
        },
    }
}
