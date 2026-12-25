//! What a server did while a command ran on it, one second after the other.

use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How long the samples of a run are kept after its end, and each look at a server too. What the run used in all
/// stays for ever, and so does what the server did in each hour.
pub const KEPT_FOR: SignedDuration = SignedDuration::from_hours(30 * 24);

/// The server under a run whose samples were kept, and how they lie in time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sampled {
    /// The moment that every sample counts its seconds from.
    #[schemars(with = "String")]
    pub from: Timestamp,
    /// How many seconds one sample stands for. One, until a run is so long that they are put together.
    pub step: u32,
    /// Nothing when the server did not say it.
    pub cores: Option<u32>,
    /// Bytes.
    pub memory: u64,
    /// The server is a container that does not say which share of its host it may use, so every number is that of the
    /// whole host. Such numbers say nothing about what the command itself needs.
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_of_the_host: bool,
    /// How many GPUs it has, and 0 for none. Nothing when nobody can tell.
    pub gpus: Option<u32>,
    /// Bytes, of all of them together. Nothing without one.
    pub gpu_memory: Option<u64>,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde hands it over so")]
const fn is_false(its: &bool) -> bool {
    !*its
}

/// One sample. A second that nobody saw has none, and nothing is made up for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sample {
    /// The end of the time that it stands for, in whole seconds since the beginning.
    pub second: u32,
    /// How many seconds were seen for it. One that came late while the step is one second stands for two.
    pub seen: u32,
    /// Thousandths of what all cores together can do.
    pub cpu: u32,
    /// Bytes in use. The most, when a sample stands for several seconds.
    pub memory: u64,
    /// Bytes in a second, as all others below. Nothing for what the server does not count.
    pub disk_read: Option<u64>,
    pub disk_written: Option<u64>,
    pub received: Option<u64>,
    pub sent: Option<u64>,
    pub gpu: Option<Gpu>,
}

/// All GPUs together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gpu {
    /// Thousandths of what all of them can do.
    pub busy: u32,
    /// Bytes in use, the most as above.
    pub memory: u64,
}

impl Sampled {
    pub fn at(&self, second: u32) -> Timestamp {
        self.from + SignedDuration::from_secs(second.into())
    }
}

impl Sample {
    /// The second behind which the time begins that it stands for.
    const fn begin(&self, step: u32) -> u32 {
        let its = if self.seen > step { self.seen } else { step };
        self.second.saturating_sub(its)
    }
}

/// The times that no sample stands for, between the first one and the last one. Each is the second behind which
/// it begins and the second that ends it.
pub fn gaps(samples: &[Sample], step: u32) -> Vec<(u32, u32)> {
    let pairs = samples.iter().zip(samples.iter().skip(1));
    pairs
        .map(|(before, next)| (before.second, next.begin(step)))
        .filter(|(from, to)| from < to)
        .collect()
}

/// The same samples with each standing for `step` seconds, which is a multiple of what it was. What happens in
/// a second becomes the average of the seconds that were seen, and what is in use the most of them.
pub fn put_together(samples: &[Sample], step: u32) -> Vec<Sample> {
    let end = |sample: &Sample| sample.second.div_ceil(step) * step;
    let parts = samples.chunk_by(|one, next| end(one) == end(next));
    parts
        .filter_map(|part| Some(one_of(part, end(part.first()?))))
        .collect()
}

/// The mean of these values, each weighted by the time that it stands for. Nothing without any. Every mean of a run
/// and of a server comes from here, so that no two screens round it in two ways.
pub fn mean(values: impl Iterator<Item = (u64, u64)>) -> Option<u64> {
    let (sum, time) = values.fold((0_u128, 0_u128), |(sum, time), (value, its)| {
        let (value, its) = (u128::from(value), u128::from(its));
        (sum.saturating_add(value * its), time + its)
    });
    u64::try_from(sum.checked_div(time)?).ok()
}

impl Sample {
    /// Each value of these samples that is known, with the seconds that it stands for.
    pub fn weighted(
        samples: &[Self],
        of: impl Fn(&Self) -> Option<u64>,
    ) -> impl Iterator<Item = (u64, u64)> {
        samples
            .iter()
            .filter_map(move |one| Some((of(one)?, u64::from(one.seen))))
    }
}

fn one_of(part: &[Sample], second: u32) -> Sample {
    let average = |of: fn(&Sample) -> Option<u64>| mean(Sample::weighted(part, of));
    let share = |of| average(of).and_then(|share| u32::try_from(share).ok());
    let gpu_memory = part.iter().filter_map(|one| Some(one.gpu?.memory)).max();
    let busy = share(|one| Some(one.gpu?.busy.into()));
    Sample {
        second,
        seen: part.iter().map(|one| one.seen).sum(),
        cpu: share(|one| Some(one.cpu.into())).unwrap_or_default(),
        memory: part.iter().map(|one| one.memory).max().unwrap_or_default(),
        disk_read: average(|one| one.disk_read),
        disk_written: average(|one| one.disk_written),
        received: average(|one| one.received),
        sent: average(|one| one.sent),
        gpu: busy
            .zip(gpu_memory)
            .map(|(busy, memory)| Gpu { busy, memory }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_time_that_nobody_saw_is_a_gap() {
        let one = |second, seen| Sample {
            second,
            seen,
            ..Sample::default()
        };
        // The third came a second late and stands for both. Between the seconds 5 and 9 nobody looked.
        let samples = [one(1, 1), one(2, 1), one(4, 2), one(5, 1), one(10, 1)];
        assert_eq!(gaps(&samples, 1), [(5, 9)]);
        // Put together, a sample stands for its whole step however much of it was seen.
        let samples = [one(4, 4), one(8, 1), one(16, 4)];
        assert_eq!(gaps(&samples, 4), [(8, 12)]);
        assert_eq!(gaps(&samples[..1], 4), []);
        assert_eq!(gaps(&[], 1), []);
    }

    #[test]
    fn samples_put_together_keep_the_average_the_most_and_every_gap() {
        let one = |second, seen, cpu, memory, gpu| Sample {
            second,
            seen,
            cpu,
            memory,
            disk_read: Some(u64::from(cpu) * 1000),
            gpu,
            ..Sample::default()
        };
        let gpu = |busy, memory| Some(Gpu { busy, memory });
        let samples = [
            one(1, 1, 100, 5, None),
            one(2, 1, 200, 9, gpu(500, 7)),
            one(4, 2, 600, 6, gpu(200, 8)),
            // Nobody saw the seconds from 5 to 12.
            one(13, 1, 40, 1, None),
        ];
        let four = put_together(&samples, 4);
        let expected = [
            // The second that stands for two counts twice, and a second without a GPU not at all for it.
            one(4, 4, 375, 9, gpu(300, 8)),
            one(16, 1, 40, 1, None),
        ];
        assert_eq!(four, expected);
        assert_eq!(gaps(&four, 4), [(4, 12)]);
        assert_eq!(put_together(&samples, 1), samples);
        // Twice in a row gives the same as once.
        assert_eq!(put_together(&four, 16), put_together(&samples, 16));
        assert_eq!(put_together(&[], 8), []);
    }
}
