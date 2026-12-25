//! How busy the open servers are, out of what is kept.

mod words;

pub(crate) use words::end;

use anyrig_base::{home::Home, lock::Lock};
use anyrig_inventory::view::{ServerView, Snapshot};
use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    look::{HourUse, Level, Look},
    money::Usd,
    server::ServerState,
};
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::{
    between::{Stretch, between, stretches},
    hours::hours,
    idle::{Use, Work, standing},
    thin::LOOKS,
    view::{HourView, Idling, Is, ServerUse, ServersUse, percent},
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
    let is_asked = |server: &&ServerView| match &asked.server {
        Some(id) => server.id == *id,
        None => server.open,
    };
    let mut servers = Vec::new();
    for server in snapshot.servers.iter().filter(is_asked) {
        servers.push(one(
            home,
            &store,
            snapshot,
            server,
            watching,
            asked.server.is_some(),
        )?);
    }
    if asked.idle {
        servers.retain(|server| server.stands.is == Is::Idle);
    }
    servers.sort_by_key(|server| {
        let is_idle = server.stands.is == Is::Idle;
        (!is_idle, std::cmp::Reverse(server.price_per_hour))
    });
    let idle = servers.iter().filter(|its| its.stands.is == Is::Idle);
    let idle_per_hour = idle
        .map(|its| its.price_per_hour)
        .try_fold(Usd::ZERO, Usd::checked_add)
        .ok_or_else(|| Refusal::internal("The prices of the idle servers do not fit together"))?;
    let hint = hint(&store, &servers, watching, asked)?;
    Ok(ServersUse {
        read_at: snapshot.read_at,
        watch: watching.on,
        idle_minutes: watching.idle_minutes,
        servers,
        idle_per_hour,
        hint,
    })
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
    let how = "Take a look now: anyrig usage --look";
    Ok(Some(if watching.on {
        format!(
            "Nobody looked at a server yet. anyrig looks once a minute while anyrig serve runs. {how}"
        )
    } else {
        format!("Nobody looked at a server yet, and usage.watch is off in config.toml. {how}")
    }))
}

/// How a server stands now, for whoever wants only that.
pub(crate) fn stands(
    home: &Home,
    store: &Store,
    snapshot: &Snapshot,
    server: &ServerView,
    watching: Watching,
) -> Result<(Vec<Look>, Use), Refusal> {
    let work = work(home, snapshot, &server.id)?;
    let now = snapshot.read_at;
    let mut back = NEAR;
    loop {
        let from = now.checked_sub(back).unwrap_or(Timestamp::MIN);
        let looks = store.looks(&server.id, from)?;
        let first = looks.first().map(|look| look.at);
        let its = standing(&looks, &work, watching.idle_for(), now);
        // It did nothing in all that was read, so it may have begun before.
        let began_earlier = matches!(&its, Use::Idle { since } if Some(*since) == first);
        if !began_earlier || back >= LOOKS {
            return Ok((looks, its));
        }
        back = (back * 4).min(LOOKS);
    }
}

/// The commands and the copies of this server. One whose anyrig died is open until the next look closes it.
/// Nobody follows it any more, so it counts as one that ended just now, and not as one that goes on.
fn work(home: &Home, snapshot: &Snapshot, server: &RecordId) -> Result<Vec<Work>, Refusal> {
    let runs = snapshot.runs.iter().filter(|run| run.server == *server);
    let copies = snapshot.copies.iter().filter(|copy| copy.server == *server);
    runs.map(|run| (&run.id, run.started_at, run.ended_at))
        .chain(copies.map(|copy| (&copy.id, copy.started_at, copy.ended_at)))
        .map(|(id, from, to)| {
            let goes_on = to.is_none() && Lock::is_held(&home.lock(id.as_str()))?;
            let to = to.or((!goes_on).then_some(snapshot.read_at));
            Ok(Work { from, to })
        })
        .collect()
}

fn one(
    home: &Home,
    store: &Store,
    snapshot: &Snapshot,
    server: &ServerView,
    watching: Watching,
    in_all: bool,
) -> Result<ServerUse, Refusal> {
    let now = snapshot.read_at;
    let (looks, its) = stands(home, store, snapshot, server, watching)?;
    let its = if server.state == ServerState::Gone {
        Use::NotKnown {
            why: "it is gone".to_owned(),
        }
    } else {
        its
    };
    let last = looks.last();
    // Over the last two looks only, because a value from before would look like one of now.
    let stretch = stretches(&looks)
        .next_back()
        .and_then(|(a, b)| between(&a, &b).ok());
    let silence = store.silence(&server.id)?;
    let silent_since = silence.as_ref().map(|its| its.since);
    let work = work(home, snapshot, &server.id)?;
    let from = now.checked_sub(DAY).unwrap_or(Timestamp::MIN);
    let day: Vec<_> = hours(&looks, &work, watching.idle_for())?;
    let total = last.and_then(|look| look.memory).map(|its| its.total);
    let idle_since = match &its {
        Use::Idle { since } => Some(*since),
        Use::Busy | Use::NotKnown { .. } => None,
    };
    let idle_in_all = in_all
        .then(|| idle_in_all(store, server, &work, watching))
        .transpose()?;
    let gpus = last.and_then(|look| look.gpus);
    let seen_gpu = gpus.filter(|gpus| gpus.count > 0);
    let words = words::words(last, stretch.as_ref(), now);
    Ok(ServerUse {
        server: server.id.clone(),
        name: server.name.clone(),
        project: server.project.clone(),
        server_type: server.server_type.clone(),
        price_per_hour: server.price_per_hour,
        open: server.open,
        stands: words::stands(&its, server, now),
        looked_at: last.map(|look| look.at),
        silent_since,
        silent_why: silence.map(|its| its.why),
        cpu_percent: cpu(stretch.as_ref()),
        cores: last.and_then(|look| look.cores),
        memory_used_bytes: last.and_then(|look| look.memory).map(|its| its.used),
        memory_total_bytes: total,
        disk_used_bytes: last.and_then(|look| look.disk).map(|its| its.used),
        disk_total_bytes: last.and_then(|look| look.disk).map(|its| its.total),
        gpus: gpus.map(|gpus| gpus.count),
        gpu_percent: seen_gpu.map(|gpus| percent(gpus.busy.into())),
        gpu_memory_used_bytes: seen_gpu.map(|gpus| gpus.memory.used),
        gpu_memory_total_bytes: seen_gpu.map(|gpus| gpus.memory.total),
        received_bytes_per_second: stretch.and_then(|its| its.received),
        sent_bytes_per_second: stretch.and_then(|its| its.sent),
        words,
        idle_cost: idle_since.and_then(|since| {
            server
                .price_per_hour
                .per_hour_for(now.duration_since(since))
        }),
        idle_in_all,
        hours: day
            .iter()
            .filter(|one| one.hour >= from)
            .map(|one| hour(one, total))
            .collect(),
        not_known: words::not_known(last, stretch.as_ref(), silent_since.is_some()),
    })
}

fn cpu(stretch: Option<&Stretch>) -> Option<f64> {
    Some(percent(stretch?.cpu?.into()))
}

/// Everything that is kept of a server's idle time: the hours that were written down, and behind them the looks
/// that are still there.
fn idle_in_all(
    store: &Store,
    server: &ServerView,
    work: &[Work],
    watching: Watching,
) -> Result<Idling, Refusal> {
    let kept = store.use_hours(&server.id, Timestamp::MIN)?;
    let looks = store.looks(&server.id, Timestamp::MIN)?;
    let mut fresh = hours(&looks, work, watching.idle_for())?;
    fresh.retain(|one| kept.iter().all(|its| its.hour != one.hour));
    let idle = kept
        .iter()
        .chain(&fresh)
        .map(|one| u64::from(one.idle_seconds));
    let seconds: u64 = idle.sum();
    let time = SignedDuration::from_secs(i64::try_from(seconds).unwrap_or(i64::MAX));
    Ok(Idling {
        seconds,
        cost: server.price_per_hour.per_hour_for(time),
    })
}

fn hour(one: &HourUse, memory: Option<u64>) -> HourView {
    let mean = |level: Option<Level>| level.map(|its| percent(its.mean));
    let most = |level: Option<Level>| level.map(|its| percent(its.most));
    let share = |used: u64| {
        let share = u128::from(used) * 1000 / u128::from(memory.filter(|all| *all > 0)?);
        Some(percent(u64::try_from(share).ok()?.min(1000)))
    };
    HourView {
        hour: one.hour,
        seconds_seen: one.seconds_seen,
        idle_seconds: one.idle_seconds,
        cpu_percent: mean(one.cpu),
        cpu_highest_percent: most(one.cpu),
        memory_percent: one.memory.and_then(|its| share(its.mean)),
        gpu_percent: mean(one.gpu),
        gpu_highest_percent: most(one.gpu),
        network_bytes_per_second: one.net.map(|its| its.mean),
    }
}
