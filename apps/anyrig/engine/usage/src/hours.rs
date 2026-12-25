//! What was seen of a server, put together into whole hours.

use std::collections::BTreeMap;

use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    look::{HourUse, Level, Look},
    sample::mean,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    between::{Gpu, Stretch},
    idle::{Work, quiet_times},
    seen::{Samples, line},
    thin::SETTLED,
};

const HOUR: i64 = 3600;

#[derive(Default)]
struct Hour {
    /// Every part of it that was seen.
    parts: Vec<Stretch>,
    /// Thousandths of a second.
    idle: u128,
}

/// The beginning of the hour that this moment lies in.
pub fn hour_of(at: Timestamp) -> Result<Timestamp, Refusal> {
    let second = at.as_second();
    Timestamp::from_second(second - second.rem_euclid(HOUR))
        .map_err(|e| Refusal::internal(format!("An hour is out of range: {e}")))
}

/// Every hour of which something was seen, first to last. A time that nobody saw is in none of them.
pub fn hours(
    looks: &[Look],
    samples: &[Samples],
    work: &[Work],
    idle_for: SignedDuration,
) -> Result<Vec<HourUse>, Refusal> {
    let mut all: BTreeMap<Timestamp, Hour> = BTreeMap::new();
    for stretch in line(looks, samples) {
        for (hour, from, to) in parts(stretch.from, stretch.to)? {
            let its = all.entry(hour).or_default();
            its.parts.extend(stretch.inside(from, to));
        }
    }
    for (from, to) in quiet_times(looks, work, idle_for) {
        for (hour, from, to) in parts(from, to)? {
            all.entry(hour).or_default().idle += to.duration_since(from).as_millis().unsigned_abs();
        }
    }
    let whole = all.into_iter().filter_map(|(hour, its)| its.whole(hour));
    Ok(whole.collect())
}

/// One server, and where its past is kept.
pub(crate) struct Kept<'a> {
    pub(crate) store: &'a Store,
    pub(crate) server: &'a RecordId,
    pub(crate) work: &'a [Work],
    pub(crate) idle_for: SignedDuration,
}

impl Kept<'_> {
    /// Every hour from this moment on of which anything is known, first to last: the ones that were written down, and
    /// behind them what is still there of each moment. `runs` are those of its runs that have samples, each with its
    /// end.
    pub(crate) fn hours<'a>(
        &self,
        from: Timestamp,
        runs: impl Iterator<Item = (&'a RecordId, Option<Timestamp>)>,
    ) -> Result<Vec<HourUse>, Refusal> {
        // Nothing is older than that, and an hour of the very first moment has no begin.
        let from = hour_of(from.max(Timestamp::UNIX_EPOCH))?;
        let mut all = self.store.use_hours(self.server, from)?;
        // Everything older was written down by then, so a long past is not read look by look.
        let settled = match self.store.thinned_at()? {
            Some(at) => hour_of(earlier(at, SETTLED))?,
            None => from,
        };
        let begin = from.max(settled);
        // A quiet time may have begun before that, and only a long one is idle.
        let looks = self.store.looks(self.server, earlier(begin, SETTLED))?;
        let runs = runs.filter(|(_, end)| end.is_none_or(|end| end >= begin));
        let samples = Samples::of_runs(self.store, runs.map(|(id, _)| id))?;
        let mut fresh = hours(&looks, &samples, self.work, self.idle_for)?;
        fresh.retain(|one| one.hour >= begin && all.iter().all(|its| its.hour != one.hour));
        all.append(&mut fresh);
        all.sort_by_key(|one| one.hour);
        Ok(all)
    }
}

fn earlier(at: Timestamp, time: SignedDuration) -> Timestamp {
    at.checked_sub(time).unwrap_or(Timestamp::MIN)
}

/// The part of a time in each hour, with that hour in front.
fn parts(
    from: Timestamp,
    to: Timestamp,
) -> Result<Vec<(Timestamp, Timestamp, Timestamp)>, Refusal> {
    let mut parts = Vec::new();
    let mut at = from;
    while at < to {
        let hour = hour_of(at)?;
        let end = hour
            .checked_add(SignedDuration::from_secs(HOUR))
            .map_err(|e| Refusal::internal(format!("An hour is out of range: {e}")))?
            .min(to);
        parts.push((hour, at, end));
        at = end;
    }
    Ok(parts)
}

impl Hour {
    /// The time of the parts in which this is known.
    fn seen(&self, is_known: impl Fn(&Stretch) -> bool) -> Option<u32> {
        let known = self.parts.iter().filter(|part| is_known(part));
        let millis: u128 = known.map(Stretch::millis).sum();
        Some(u32::try_from(millis / 1000).ok()?.min(3600))
    }

    fn level(&self, of: impl Fn(&Stretch) -> Option<u64>) -> Option<Level> {
        Some(Level {
            mean: mean(self.parts.iter().filter_map(|part| part.weighted(&of)))?,
            most: self.parts.iter().filter_map(&of).max()?,
        })
    }

    /// Nothing when less than a second of it was seen.
    fn whole(&self, hour: Timestamp) -> Option<HourUse> {
        let gpu = |part: &Stretch| match part.gpu {
            Gpu::Seen { busy, .. } => Some(busy.into()),
            Gpu::None | Gpu::TooFar | Gpu::Unread => None,
        };
        let seconds_seen = self.seen(|_| true)?;
        (seconds_seen > 0).then_some(HourUse {
            hour,
            seconds_seen,
            idle_seconds: u32::try_from(self.idle / 1000).ok()?.min(seconds_seen),
            cpu: self.level(|part| part.cpu.map(u64::from)),
            memory: self.level(|part| part.memory),
            gpu_seconds: self.seen(|part| gpu(part).is_some())?,
            gpu: self.level(gpu),
            net: self.level(Stretch::net),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::between::tests::{at, look};

    #[test]
    fn hours_keep_the_mean_and_only_long_quiet_times_are_idle() {
        // Half an hour at 20 percent, then nothing. It begins at a whole hour.
        let looks: Vec<_> = (0..=180)
            .map(|minute: i64| look(minute, minute.min(30).unsigned_abs() * 1200, 0))
            .collect();
        let all = hours(&looks, &[], &[], SignedDuration::from_hours(1)).expect("hours");
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].hour, at(0));
        let cpu = |mean, most| Some(Level { mean, most });
        assert_eq!((all[0].cpu, all[0].idle_seconds), (cpu(100, 200), 1800));
        assert_eq!((all[1].cpu, all[1].idle_seconds), (cpu(0, 0), 3600));
        assert_eq!((all[1].seconds_seen, all[1].gpu), (3600, None));
    }
}
