//! From what the server's kernel counts to what happened in each second.

use std::collections::BTreeMap;

use anyrig_types::sample::{Gpu, Sample};
use jiff::{SignedDuration, Timestamp};

/// Two readings that are further apart than this, in hundredths of a second, leave a gap. What happened between
/// them would else be spread over seconds that nobody saw.
const TOO_FAR: u64 = 250;
/// The last reading comes when the command ends. Shorter than this after the one before, it says too little.
const TOO_SHORT: u64 = 25;
/// For how many readings the last word of a GPU holds.
const OLD: u32 = 2;
/// Linux counts what a disk moved in parts of this size, whatever the disk itself does.
const SECTOR: u64 = 512;
const KIB: u64 = 1024;

/// What the script says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Word {
    /// How many cores the server has, and how much memory in bytes.
    Size(Option<u32>, u64),
    /// What its kernel has counted so far. True for the reading after the end of the command.
    Counts(Counts, bool),
    Gpu(u8, OneGpu),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counts {
    /// Hundredths of a second since the server started.
    at: u64,
    /// The time of all cores in which they worked, and in which they did not.
    busy: u64,
    idle: [u64; 3],
    /// Bytes that a program could still get.
    free: u64,
    disk_read: u64,
    disk_written: u64,
    received: u64,
    sent: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct OneGpu {
    /// Hundredths.
    busy: u32,
    used: u64,
    total: u64,
}

impl Word {
    /// Nothing for what this version does not know.
    pub(super) fn of(text: &str) -> Option<Self> {
        let (kind, rest) = text.split_once(' ')?;
        match kind {
            "h" => {
                let (cores, memory) = rest.split_once(' ')?;
                let cores = cores.parse().ok().filter(|cores| *cores > 0);
                Some(Self::Size(
                    cores,
                    memory.parse::<u64>().ok()?.checked_mul(KIB)?,
                ))
            }
            "s" | "e" => Some(Self::Counts(Counts::of(rest)?, kind == "e")),
            "g" => {
                let mut words = rest.split(',').map(str::trim);
                let index = words.next()?.parse().ok()?;
                let mut number = || words.next()?.parse::<u64>().ok();
                let busy = u32::try_from(number()?.min(100)).ok()?;
                let mut bytes = || Some(u64::from(u32::try_from(number()?).ok()?) * KIB * KIB);
                let (used, total) = (bytes()?, bytes()?);
                Some(Self::Gpu(index, OneGpu { busy, used, total }))
            }
            _ => None,
        }
    }
}

impl Counts {
    fn of(text: &str) -> Option<Self> {
        let (at, rest) = text.split_once(' ')?;
        let (seconds, parts) = at.split_once('.')?;
        let at = seconds.parse::<u32>().ok()?;
        let at = u64::from(at) * 100 + u64::from(parts.parse::<u8>().ok()?);
        let numbers: Option<Vec<u64>> = rest.split(' ').map(|word| word.parse().ok()).collect();
        let [
            user,
            nice,
            system,
            idle,
            waits,
            irq,
            soft,
            stolen,
            free,
            disk_read,
            disk_written,
            received,
            sent,
        ] = numbers?.try_into().ok()?;
        Some(Self {
            at,
            busy: [user, nice, system, irq, soft]
                .into_iter()
                .try_fold(0, u64::checked_add)?,
            // What the machine below gave to somebody else was no work of this server.
            idle: [idle, waits, stolen],
            free: free.checked_mul(KIB)?,
            disk_read: disk_read.checked_mul(SECTOR)?,
            disk_written: disk_written.checked_mul(SECTOR)?,
            received,
            sent,
        })
    }

    /// The whole second that it is nearest to.
    const fn second(&self) -> u64 {
        (self.at + 50) / 100
    }
}

/// Makes a sample of every two readings.
#[derive(Debug, Default)]
pub(super) struct Rates {
    memory: u64,
    /// The second of the server that all others are counted from.
    from: u64,
    /// The reading before, and its second.
    before: Option<(u32, Counts)>,
    /// What each GPU said last, and how many readings ago.
    gpus: BTreeMap<u8, (OneGpu, u32)>,
    /// How many there were at the reading before. Their words come one by one.
    known: usize,
}

impl Rates {
    pub(super) const fn has_memory(&mut self, memory: u64) {
        self.memory = memory;
    }

    pub(super) fn has_gpu(&mut self, index: u8, one: OneGpu) {
        self.gpus.insert(index, (one, 0));
    }

    /// The GPUs, once all of them have said something.
    pub(super) fn gpus(&self) -> Option<(u32, u64)> {
        let is_known = self.known > 0 && self.known == self.gpus.len();
        let memory = self.gpus.values().map(|(one, _)| one.total).sum();
        is_known.then_some((u32::try_from(self.known).ok()?, memory))
    }

    /// The moment that the seconds are counted from, when the first reading came at this one.
    pub(super) fn begin(&self, came: Timestamp) -> Timestamp {
        let at = self.before.map_or(0, |(_, first)| first.at);
        let late = i64::try_from(at).unwrap_or_default()
            - i64::try_from(self.from * 100).unwrap_or_default();
        came - SignedDuration::from_millis(late * 10)
    }

    /// The sample that ends with this reading. Nothing for the first one, for the first one after a gap, and for
    /// one that says too little by itself.
    pub(super) fn next(&mut self, now: Counts, is_last: bool) -> Option<Sample> {
        let gpu = self.gpu();
        let Some((second_before, before)) = &self.before else {
            self.from = now.second();
            self.before = Some((0, now));
            return None;
        };
        let passed = now.at.checked_sub(before.at)?;
        let mut second = u32::try_from(now.second().saturating_sub(self.from)).ok()?;
        if second <= *second_before {
            if !is_last || passed < TOO_SHORT {
                // The next one then stands for this time too.
                return None;
            }
            second = second_before + 1;
        }
        let sample = Self::between(before, &now, passed).map(|sample| Sample {
            second,
            seen: second - second_before,
            memory: self.memory.saturating_sub(now.free),
            gpu,
            ..sample
        });
        self.before = Some((second, now));
        sample
    }

    /// What happened between the two. Nothing when they are too far apart, or when something was counted from the
    /// beginning again, as for a device that went away and came back.
    fn between(before: &Counts, now: &Counts, passed: u64) -> Option<Sample> {
        if passed == 0 || passed >= TOO_FAR {
            return None;
        }
        let rate = |before: u64, now: u64| {
            let more = u128::from(now.checked_sub(before)?);
            u64::try_from(more * 100 / u128::from(passed)).ok()
        };
        let busy = u128::from(now.busy.checked_sub(before.busy)?);
        // The kernel itself takes a little of these back now and then.
        let pairs = before.idle.iter().zip(&now.idle);
        let idle = pairs.map(|(before, now)| u128::from(now.saturating_sub(*before)));
        let idle: u128 = idle.sum();
        let cpu = (busy * 1000).checked_div(busy + idle)?;
        Some(Sample {
            cpu: u32::try_from(cpu).ok()?,
            disk_read: rate(before.disk_read, now.disk_read)?,
            disk_written: rate(before.disk_written, now.disk_written)?,
            received: rate(before.received, now.received)?,
            sent: rate(before.sent, now.sent)?,
            ..Sample::default()
        })
    }

    /// All GPUs together. Nothing while one of them says nothing, because the rest would look like all of them.
    fn gpu(&mut self) -> Option<Gpu> {
        let is_known = self.known > 0 && self.known == self.gpus.len();
        self.known = self.gpus.len();
        let is_fresh = self.gpus.values().all(|(_, age)| *age < OLD);
        for (_, age) in self.gpus.values_mut() {
            *age += 1;
        }
        let all = || self.gpus.values().map(|(one, _)| one);
        let busy: u32 = all().map(|one| one.busy * 10).sum();
        (is_known && is_fresh).then_some(Gpu {
            busy: busy.checked_div(u32::try_from(self.known).ok()?)?,
            memory: all().map(|one| one.used).sum(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reading at this moment of a server with one core. It works a quarter of the time, reads 1 MB and sends
    /// 200 kB in each second, and stands still in none of the numbers.
    fn at(hundredths: u64) -> Counts {
        let text = format!(
            "{}.{:02} {} 0 0 {} 0 0 0 0 600 {} 0 50 {}",
            hundredths / 100,
            hundredths % 100,
            hundredths / 4,
            hundredths - hundredths / 4,
            hundredths * 1_000_000 / 512 / 100,
            hundredths * 2000,
        );
        Counts::of(&text).expect("a reading")
    }

    fn rates() -> Rates {
        let mut rates = Rates::default();
        rates.has_memory(1000 * KIB);
        rates
    }

    /// The seconds that came out, and how many each stands for.
    fn seconds(readings: &[u64], last: Option<u64>) -> Vec<(u32, u32)> {
        let mut rates = rates();
        let all = readings
            .iter()
            .map(|at| (*at, false))
            .chain(last.map(|at| (at, true)));
        let samples = all.filter_map(|(hundredths, is_last)| rates.next(at(hundredths), is_last));
        samples
            .inspect(|sample| {
                assert!((230..=260).contains(&sample.cpu), "{sample:?}");
                assert!(
                    (900_000..1_100_000).contains(&sample.disk_read),
                    "{sample:?}"
                );
                assert_eq!((sample.sent, sample.received), (200_000, 0));
                assert_eq!(sample.memory, 400 * KIB);
            })
            .map(|sample| (sample.second, sample.seen))
            .collect()
    }

    #[test]
    fn each_second_gets_one_sample_whenever_the_command_began() {
        for begin in [1000, 1019, 1049, 1050, 1097] {
            let readings = [begin, 1101, 1200, 1300, 1402];
            let found = seconds(&readings, Some(1410));
            let first = if begin < 1050 { 1 } else { 0 };
            let expected: Vec<_> = (1..=3 + first).map(|second| (second, 1)).collect();
            assert_eq!(found, expected, "{begin}");
        }
    }

    #[test]
    fn what_a_short_command_did_is_not_lost() {
        assert_eq!(seconds(&[1010], Some(1050)), [(1, 1)]);
        assert_eq!(seconds(&[1060], Some(1090)), [(1, 1)]);
        assert_eq!(seconds(&[1010, 1100], Some(1140)), [(1, 1), (2, 1)]);
        assert_eq!(seconds(&[1010], Some(1020)), []);
        assert_eq!(seconds(&[1010], None), []);
    }

    #[test]
    fn a_reading_that_came_late_stands_for_both_seconds_and_a_longer_silence_is_a_gap() {
        // The one of the third second came at 13.60, and the next one had no second left for itself.
        assert_eq!(
            seconds(&[1000, 1100, 1200, 1360, 1400, 1500], None),
            [(1, 1), (2, 1), (4, 2), (5, 1)]
        );
        let found = seconds(&[1000, 1100, 5100, 5200], None);
        assert_eq!(found, [(1, 1), (42, 1)]);
    }

    #[test]
    fn a_count_that_began_again_makes_no_number() {
        let mut rates = rates();
        assert_eq!(rates.next(at(1000), false), None);
        let mut less = at(1100);
        less.received = 3;
        assert_eq!(rates.next(less, false), None);
        let mut next = at(1200);
        next.received = 5;
        // The kernel takes back a little of the time in which nothing ran, and that is no new beginning.
        next.idle[1] = less.idle[1].saturating_sub(1);
        let sample = rates.next(next, false).expect("a sample");
        assert_eq!((sample.second, sample.seen, sample.received), (2, 1, 2));
        // A clock that goes back can only be another server.
        assert_eq!(rates.next(at(100), false), None);
    }

    #[test]
    fn gpus_count_only_while_all_of_them_say_something() {
        let mut rates = rates();
        let says = |rates: &mut Rates, index, busy| {
            let text = format!("g {index}, {busy}, 100, 1000");
            let Some(Word::Gpu(index, one)) = Word::of(&text) else {
                panic!("{text} is not read");
            };
            rates.has_gpu(index, one);
        };
        let mut second = 1000;
        let mut next = |rates: &mut Rates| {
            second += 100;
            rates.next(at(second), false).and_then(|sample| sample.gpu)
        };
        assert_eq!(next(&mut rates), None);
        says(&mut rates, 0, 50);
        // The second one may be on its way.
        assert_eq!(
            (next(&mut rates), rates.gpus().map(|(count, _)| count)),
            (None, Some(1))
        );
        says(&mut rates, 1, 100);
        assert_eq!(
            (next(&mut rates), rates.gpus()),
            (None, Some((2, 2000 * KIB * KIB)))
        );
        let both = |busy| {
            Some(Gpu {
                busy,
                memory: 200 * KIB * KIB,
            })
        };
        // A word holds for one reading more, because the two clocks are not the same.
        says(&mut rates, 0, 50);
        assert_eq!(next(&mut rates), both(750));
        says(&mut rates, 0, 30);
        // By now the second one is silent for too long.
        assert_eq!(next(&mut rates), None);
        says(&mut rates, 1, 40);
        assert_eq!(next(&mut rates), both(350));
    }

    #[test]
    fn what_is_no_number_is_no_reading() {
        for text in [
            "",
            "s",
            "h 4",
            "h 4 x",
            "s 1.00 1 2 3",
            "s 1 1 1 1 1 1 1 1 1 1 1 1 1 1",
            "s 1.00 1 1 1 1 1 1 1 1 1 1 1 1 -1",
            "s 1.00 1 1 1 1 1 1 1 1 1 1 1 1 1 1",
            "g 0, [N/A], 5, 6",
            "g 0, 5, 5",
            "x 1 2 3",
        ] {
            assert_eq!(Word::of(text), None, "{text:?}");
        }
        assert_eq!(Word::of("h 0 5"), Some(Word::Size(None, 5 * KIB)));
        let most = format!("s 1.00{}", format!(" {}", u64::MAX).repeat(13));
        assert_eq!(Word::of(&most), None);
    }
}
