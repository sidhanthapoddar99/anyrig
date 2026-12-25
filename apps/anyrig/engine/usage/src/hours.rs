//! The looks at a server put together into whole hours.

use std::collections::BTreeMap;

use anyrig_types::{
    cause::Refusal,
    look::{HourUse, Level, Look},
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    between::{Gpu, Stretch, between, stretches},
    idle::{Work, quiet_times},
};

const HOUR: i64 = 3600;

/// A mean that grows, weighted by the time that each value stands for.
#[derive(Default)]
struct Mean {
    millis: u128,
    sum: u128,
    most: u64,
}

impl Mean {
    fn add(&mut self, value: u64, millis: u128) {
        self.millis += millis;
        self.sum += u128::from(value) * millis;
        self.most = self.most.max(value);
    }

    fn level(&self) -> Option<Level> {
        let mean = self.sum.checked_div(self.millis)?;
        Some(Level {
            mean: u64::try_from(mean).ok()?,
            most: self.most,
        })
    }
}

#[derive(Default)]
struct Hour {
    seen: u128,
    idle: u128,
    cpu: Mean,
    memory: Mean,
    gpu: Mean,
    net: Mean,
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
    work: &[Work],
    idle_for: SignedDuration,
) -> Result<Vec<HourUse>, Refusal> {
    let mut all: BTreeMap<Timestamp, Hour> = BTreeMap::new();
    for (a, b) in stretches(looks) {
        let Ok(stretch) = between(&a, &b) else {
            continue;
        };
        for (hour, millis) in parts(stretch.from, stretch.to)? {
            all.entry(hour).or_default().add(&stretch, millis);
        }
    }
    for (from, to) in quiet_times(looks, work, idle_for) {
        for (hour, millis) in parts(from, to)? {
            all.entry(hour).or_default().idle += millis;
        }
    }
    let whole = all.into_iter().filter_map(|(hour, its)| its.whole(hour));
    Ok(whole.collect())
}

/// The part of a time in each hour, in thousandths of a second.
fn parts(from: Timestamp, to: Timestamp) -> Result<Vec<(Timestamp, u128)>, Refusal> {
    let mut parts = Vec::new();
    let mut at = from;
    while at < to {
        let hour = hour_of(at)?;
        let end = hour
            .checked_add(SignedDuration::from_secs(HOUR))
            .map_err(|e| Refusal::internal(format!("An hour is out of range: {e}")))?
            .min(to);
        let millis = u128::try_from(end.duration_since(at).as_millis()).unwrap_or_default();
        parts.push((hour, millis));
        at = end;
    }
    Ok(parts)
}

impl Hour {
    fn add(&mut self, stretch: &Stretch, millis: u128) {
        self.seen += millis;
        if let Some(cpu) = stretch.cpu {
            self.cpu.add(cpu.into(), millis);
        }
        if let Some(memory) = stretch.memory {
            self.memory.add(memory, millis);
        }
        if let Gpu::Seen { busy, .. } = stretch.gpu {
            self.gpu.add(busy.into(), millis);
        }
        if let Some(net) = stretch.net() {
            self.net.add(net, millis);
        }
    }

    /// Nothing when less than a second of it was seen.
    fn whole(&self, hour: Timestamp) -> Option<HourUse> {
        let seconds = |millis: u128| u32::try_from(millis / 1000).ok();
        let seconds_seen = seconds(self.seen)?.min(3600);
        (seconds_seen > 0).then_some(HourUse {
            hour,
            seconds_seen,
            idle_seconds: seconds(self.idle)?.min(seconds_seen),
            cpu: self.cpu.level(),
            memory: self.memory.level(),
            gpu_seconds: seconds(self.gpu.millis)?.min(3600),
            gpu: self.gpu.level(),
            net: self.net.level(),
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
        let all = hours(&looks, &[], SignedDuration::from_hours(1)).expect("hours");
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].hour, at(0));
        let cpu = |mean, most| Some(Level { mean, most });
        assert_eq!((all[0].cpu, all[0].idle_seconds), (cpu(100, 200), 1800));
        assert_eq!((all[1].cpu, all[1].idle_seconds), (cpu(0, 0), 3600));
        assert_eq!((all[1].seconds_seen, all[1].gpu), (3600, None));
    }
}
