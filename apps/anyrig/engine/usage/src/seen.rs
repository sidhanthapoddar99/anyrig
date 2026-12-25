//! What was seen of a server, as one line of time.
//!
//! There are two ways to see it: the looks, some minutes apart, and the samples of a run, one a second. Nobody looks
//! at a server while samples of it come, and where there are both the samples count and the looks do not. So no
//! moment counts twice, and whoever asks for one gets the same number from here.

use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    look::{Filled, GpuLook, Look},
    record::{Body, Record, Run},
    sample::{Sample, Sampled},
};
use jiff::{SignedDuration, Timestamp};

use crate::between::{FAR, Gpu, Stretch, between, stretches};

/// All that was seen of one run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// Whether every second was seen. Without that no peak is certain.
    pub every_second: bool,
    pub cores: Option<u32>,
    /// Bytes.
    pub memory: Option<u64>,
    /// 0 for none.
    pub gpus: Option<u32>,
    /// Bytes, of all of them together.
    pub gpu_memory: Option<u64>,
    /// First to last. A time that nobody saw is in none of them.
    pub parts: Vec<Stretch>,
}

/// The samples of one run, and how they lie in time.
#[derive(Clone, Debug)]
pub struct Samples {
    pub sampled: Sampled,
    pub all: Vec<Sample>,
}

/// How a server was when somebody last saw it. What nobody could tell is nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub at: Timestamp,
    /// The mean of the time until then, in thousandths.
    pub cpu: Option<u32>,
    pub cores: Option<u32>,
    pub memory: Option<Filled>,
    pub disk: Option<Filled>,
    pub gpus: Option<GpuLook>,
    /// Bytes in a second.
    pub received: Option<u64>,
    pub sent: Option<u64>,
    pub by: By,
}

/// Who saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Two looks in a row, so what it counts is known.
    Looks,
    /// One look, or two with a restart or a long time between them.
    OneLook,
    /// The samples of a run.
    Samples,
}

impl Samples {
    /// Those of this run. Nothing when it has none.
    pub fn of(store: &Store, id: &RecordId, run: &Run) -> Result<Option<Self>, Refusal> {
        let Some(sampled) = run.sampled else {
            return Ok(None);
        };
        let all = store.samples(id)?;
        Ok((!all.is_empty()).then_some(Self { sampled, all }))
    }

    /// The samples of these runs, by the records as they stand now.
    pub fn of_runs<'a>(
        store: &Store,
        runs: impl Iterator<Item = &'a RecordId>,
    ) -> Result<Vec<Self>, Refusal> {
        let mut found = Vec::new();
        for id in runs {
            if let Some(Row::Sound(record)) = store.get(id)?
                && let Body::Run(run) = &record.body
            {
                found.extend(Self::of(store, id, run)?);
            }
        }
        Ok(found)
    }

    /// Each sample as the time that it stands for. A time that nobody saw is in none of them.
    pub fn stretches(&self) -> impl Iterator<Item = Stretch> {
        let sampled = &self.sampled;
        // A host with 64 busy cores says nothing about a container on it.
        let is_own = !sampled.is_of_the_host;
        self.all.iter().map(move |one| Stretch {
            from: sampled.at(one.second.saturating_sub(one.seen)),
            to: sampled.at(one.second),
            cpu: is_own.then_some(one.cpu),
            memory: is_own.then_some(one.memory),
            disk_written: one.disk_written,
            received: one.received,
            sent: one.sent,
            gpu: match (sampled.gpus, one.gpu) {
                (Some(0), _) => Gpu::None,
                (_, Some(gpu)) => Gpu::Seen {
                    busy: gpu.busy,
                    memory: gpu.memory,
                },
                (_, None) => Gpu::Unread,
            },
        })
    }

    fn now(&self) -> Option<Now> {
        let (sampled, last) = (&self.sampled, self.all.last()?);
        let is_own = !sampled.is_of_the_host;
        let gpus = match (sampled.gpus, last.gpu, sampled.gpu_memory) {
            (Some(0), _, _) => Some(GpuLook::NONE),
            (Some(count), Some(gpu), Some(total)) => Some(GpuLook {
                count,
                busy: gpu.busy,
                memory: Filled {
                    used: gpu.memory,
                    total,
                },
            }),
            _ => None,
        };
        Some(Now {
            at: sampled.at(last.second),
            cpu: is_own.then_some(last.cpu),
            cores: sampled.cores.filter(|_| is_own),
            memory: is_own.then_some(Filled {
                used: last.memory,
                total: sampled.memory,
            }),
            // Only a look reads it.
            disk: None,
            gpus,
            received: last.received,
            sent: last.sent,
            by: By::Samples,
        })
    }
}

impl Now {
    /// The newest that is kept, whichever way it was seen.
    pub fn of(looks: &[Look], samples: &[Samples]) -> Option<Self> {
        let of_samples = samples.iter().filter_map(Samples::now);
        let of_looks = looks.last().map(|last| {
            // Over the last two looks only, because a value from before would look like one of now.
            let pair = stretches(looks).next_back();
            let stretch = pair.and_then(|(a, b)| between(&a, &b).ok());
            Self {
                at: last.at,
                cpu: stretch.and_then(|its| its.cpu),
                cores: last.cores,
                memory: last.memory,
                disk: last.disk,
                gpus: last.gpus,
                received: stretch.and_then(|its| its.received),
                sent: stretch.and_then(|its| its.sent),
                by: if stretch.is_some() {
                    By::Looks
                } else {
                    By::OneLook
                },
            }
        });
        of_looks
            .into_iter()
            .chain(of_samples)
            .max_by_key(|its| its.at)
    }

    /// Bytes in a second, both ways together.
    pub fn net(&self) -> Option<u64> {
        self.received?.checked_add(self.sent?)
    }
}

/// Everything that was seen, first to last, and no moment twice.
pub fn line(looks: &[Look], samples: &[Samples]) -> Vec<Stretch> {
    let mut fine: Vec<_> = samples.iter().flat_map(Samples::stretches).collect();
    fine.sort_by_key(|one| one.from);
    let mut line: Vec<Stretch> = Vec::with_capacity(fine.len());
    for one in fine {
        // Two runs at once on a server both saw the same.
        let begin = line.last().map_or(one.from, |last| last.to.max(one.from));
        line.extend(one.inside(begin, one.to));
    }
    let fine = line.clone();
    for (a, b) in stretches(looks) {
        if let Ok(whole) = between(&a, &b) {
            line.extend(whole.without(&fine));
        }
    }
    line.sort_by_key(|one| one.from);
    line
}

impl Stretch {
    /// The part of it between these two moments.
    pub(crate) fn inside(&self, from: Timestamp, to: Timestamp) -> Option<Self> {
        let (from, to) = (self.from.max(from), self.to.min(to));
        (from < to).then_some(Self { from, to, ..*self })
    }

    /// The times of it that none of these lies in, and what is left for them of its means. These are in order, and
    /// none lies over another.
    fn without(&self, fine: &[Self]) -> Vec<Self> {
        let begin = fine.partition_point(|one| one.to <= self.from);
        let inside: Vec<_> = fine[begin..]
            .iter()
            .take_while(|one| one.from < self.to)
            .filter_map(|one| one.inside(self.from, self.to))
            .collect();
        if inside.is_empty() {
            return vec![*self];
        }
        // A mean over all of it, less what the parts are known to have had.
        let rest = |of: fn(&Self) -> Option<u64>| {
            let mut left = u128::from(of(self)?) * self.millis();
            let mut time = self.millis();
            for part in &inside {
                left = left.saturating_sub(u128::from(of(part)?) * part.millis());
                time = time.saturating_sub(part.millis());
            }
            u64::try_from(left.checked_div(time)?).ok()
        };
        let share = rest(|one| one.cpu.map(u64::from)).map(|share| share.min(1000));
        let rest = Self {
            cpu: share.and_then(|share| u32::try_from(share).ok()),
            received: rest(|one| one.received),
            sent: rest(|one| one.sent),
            ..*self
        };
        let begins = std::iter::once(self.from).chain(inside.iter().map(|one| one.to));
        let ends = inside.iter().map(|one| one.from).chain([self.to]);
        begins
            .zip(ends)
            .filter_map(|(from, to)| rest.inside(from, to))
            .collect()
    }
}

/// All that was seen of this run. Nothing when nobody saw anything of it, and nothing without its end.
pub fn of_run(store: &Store, record: &Record) -> Result<Option<Seen>, Refusal> {
    let Body::Run(run) = &record.body else {
        return Ok(None);
    };
    let Some(ended) = run.ended_at else {
        return Ok(None);
    };
    if let Some(samples) = Samples::of(store, &record.id, run)? {
        let sampled = &samples.sampled;
        let is_own = !sampled.is_of_the_host;
        return Ok(Some(Seen {
            every_second: true,
            cores: sampled.cores.filter(|_| is_own),
            memory: is_own.then_some(sampled.memory),
            gpus: sampled.gpus,
            gpu_memory: sampled.gpu_memory,
            parts: samples.stretches().collect(),
        }));
    }
    let from = record.created_at.checked_sub(FAR).unwrap_or(Timestamp::MIN);
    let looks = store.looks(&run.server, from)?;
    let mut seen = Seen::default();
    for (a, b) in stretches(&looks) {
        let Ok(stretch) = between(&a, &b) else {
            continue;
        };
        let Some(inside) = stretch.inside(record.created_at, ended) else {
            continue;
        };
        if !belongs(inside.time(), stretch.time()) {
            continue;
        }
        seen.cores = b.cores.or(seen.cores);
        seen.memory = b.memory.map(|its| its.total).or(seen.memory);
        if let Some(gpus) = b.gpus {
            seen.gpus = Some(gpus.count);
            seen.gpu_memory = Some(gpus.memory.total);
        }
        seen.parts.push(inside);
    }
    Ok((!seen.parts.is_empty()).then_some(seen))
}

/// Whether a time between two looks says something of the run: nine tenths of it have to lie inside. The rest
/// would mix in what the server did before or behind it.
fn belongs(inside: SignedDuration, all: SignedDuration) -> bool {
    inside.as_millis() * 10 >= all.as_millis() * 9
}

#[cfg(test)]
mod tests {
    use anyrig_types::sample::Gpu as OneGpu;

    use super::*;
    use crate::between::tests::{at, look};

    /// Samples of a server with one core, from this minute on, each for one second.
    pub(crate) fn samples(minute: i64, seconds: u32, cpu: u32) -> Samples {
        let sampled = Sampled {
            from: at(minute),
            step: 1,
            cores: Some(1),
            memory: 1000,
            is_of_the_host: false,
            gpus: Some(0),
            gpu_memory: None,
        };
        let one = |second| Sample {
            second,
            seen: 1,
            cpu,
            memory: 700,
            sent: Some(100),
            received: Some(0),
            ..Sample::default()
        };
        Samples {
            sampled,
            all: (1..=seconds).map(one).collect(),
        }
    }

    fn worked(line: &[Stretch]) -> u128 {
        let its = line.iter().filter_map(|one| Some((one.cpu?, one.millis())));
        its.map(|(cpu, millis)| u128::from(cpu) * millis).sum()
    }

    #[test]
    fn a_moment_that_was_seen_twice_counts_once_and_the_sum_stays_true() {
        // Ten minutes of which the server worked five: the two that were sampled at full work, and three others.
        let looks = [look(10, 0, 0), look(20, 30_000, 60_000)];
        let fine = samples(12, 120, 1000);
        let line = line(&looks, std::slice::from_ref(&fine));
        assert_eq!(line.len(), 122);
        let time: u128 = line.iter().map(Stretch::millis).sum();
        assert_eq!((time, worked(&line)), (600_000, 300_000 * 1000));
        // Three of the eight minutes that nobody sampled.
        assert_eq!((line[0].cpu, line[0].to), (Some(375), at(12)));
        assert_eq!((line[121].cpu, line[121].from), (Some(375), at(14)));
        // 60 kB in all, and 12 kB of them while it was sampled.
        assert_eq!(line[0].sent, Some(100));
        assert_eq!(line[1].memory, Some(700));
        // Twice the same run is no second time.
        let twice = super::line(&looks, &[fine.clone(), fine]);
        assert_eq!(twice, line);
    }

    #[test]
    fn samples_alone_are_enough_and_a_gap_in_them_stays_one() {
        let mut fine = samples(12, 10, 500);
        fine.all.drain(3..7);
        let line = line(&[], &[fine]);
        assert_eq!(line.len(), 6);
        assert_eq!(worked(&line), 6 * 500 * 1000);
        assert_eq!(line[3].from.duration_since(line[2].to).as_secs(), 4);
    }

    #[test]
    fn the_newest_word_is_the_one_of_now_whoever_saw_it() {
        let looks = [look(10, 0, 0), look(20, 6000, 600_000)];
        let now = |looks: &[Look], fine: &[Samples]| Now::of(looks, fine).expect("seen");
        let its = now(&looks, &[samples(12, 60, 900)]);
        assert_eq!((its.at, its.cpu, its.sent), (at(20), Some(100), Some(1000)));
        let its = now(&looks, &[samples(20, 60, 900)]);
        assert_eq!((its.at, its.cpu, its.sent), (at(21), Some(900), Some(100)));
        assert_eq!((its.disk, its.gpus), (None, Some(GpuLook::NONE)));
        // One look alone says nothing about what is counted.
        let its = now(&looks[..1], &[]);
        assert_eq!(
            (its.by, its.cpu, its.memory.is_some()),
            (By::OneLook, None, true)
        );
        assert_eq!(Now::of(&[], &[]), None);
    }

    #[test]
    fn the_numbers_of_a_whole_host_are_no_word_about_a_container_on_it() {
        let mut fine = samples(12, 10, 500);
        fine.sampled.is_of_the_host = true;
        fine.sampled.gpus = Some(1);
        fine.sampled.gpu_memory = Some(80);
        fine.all[9].gpu = Some(OneGpu {
            busy: 300,
            memory: 9,
        });
        let last = fine.stretches().last().expect("one");
        assert_eq!((last.cpu, last.memory, last.sent), (None, None, Some(100)));
        assert_eq!(
            last.gpu,
            Gpu::Seen {
                busy: 300,
                memory: 9
            }
        );
        let first = fine.stretches().next().expect("one");
        assert_eq!(first.gpu, Gpu::Unread);
        let now = Now::of(&[], &[fine]).expect("seen");
        assert_eq!((now.cpu, now.cores, now.memory), (None, None, None));
        assert_eq!(now.gpus.map(|gpus| gpus.busy), Some(300));
    }
}
