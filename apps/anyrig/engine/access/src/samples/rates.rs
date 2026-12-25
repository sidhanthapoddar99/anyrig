//! From what the server's kernel counts to what happened in each second.

use std::collections::BTreeMap;

use anyrig_types::{
    look::{GpuLook, per_second},
    sample::{Gpu, Sample},
};
use jiff::{SignedDuration, Timestamp};

use crate::counters::{Counts, Gpus, OneGpu, Size, together};

/// Two readings that are further apart than this, in hundredths of a second, leave a gap. What happened between
/// them would else be spread over seconds that nobody saw.
const TOO_FAR: u64 = 250;
/// The last reading comes when the command ends. Shorter than this after the one before, it says too little.
const TOO_SHORT: u64 = 25;
/// For how many readings the last word of a GPU holds.
const OLD: u32 = 2;

/// The whole second that a reading is nearest to.
const fn second(counts: &Counts) -> u64 {
    (counts.at + 50) / 100
}

/// Makes a sample of every two readings.
#[derive(Debug, Default)]
pub(super) struct Rates {
    size: Option<Size>,
    /// The second of the server that all others are counted from.
    from: u64,
    /// The reading before, and its second.
    before: Option<(u32, Counts)>,
    /// What each GPU said last, and how many readings ago.
    gpus: BTreeMap<u8, (OneGpu, u32)>,
    /// How many there were at the reading before. Their words come one by one.
    known: usize,
    /// What is known without a word of a single one.
    word: Option<Gpus>,
}

impl Rates {
    pub(super) const fn has_size(&mut self, size: Size) {
        self.size = Some(size);
    }

    /// Whether there is none, or one that does not say what it does.
    pub(super) const fn has_gpus(&mut self, word: Gpus) {
        self.word = Some(word);
    }

    pub(super) fn has_gpu(&mut self, index: u8, one: OneGpu) {
        self.gpus.insert(index, (one, 0));
    }

    /// The GPUs, once all of them have said something. Without one the count is 0.
    pub(super) fn gpus(&self) -> Option<GpuLook> {
        match self.word {
            Some(Gpus::None) => Some(GpuLook::NONE),
            // The others would look like all of them.
            Some(Gpus::Unread) => None,
            Some(Gpus::Asked) | None => {
                let is_known = self.known > 0 && self.known == self.gpus.len();
                together(self.gpus.values().map(|(one, _)| one)).filter(|_| is_known)
            }
        }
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
            self.from = second(&now);
            self.before = Some((0, now));
            return None;
        };
        let passed = now.at.checked_sub(before.at)?;
        let mut at = u32::try_from(second(&now).saturating_sub(self.from)).ok()?;
        if at <= *second_before {
            if !is_last || passed < TOO_SHORT {
                // The next one then stands for this time too.
                return None;
            }
            at = second_before + 1;
        }
        let between = self
            .size
            .and_then(|size| Self::between(&size, before, &now, passed));
        let sample = between.map(|sample| Sample {
            second: at,
            seen: at - second_before,
            gpu,
            ..sample
        });
        self.before = Some((at, now));
        sample
    }

    /// What happened between the two. Nothing when they are too far apart, or when something was counted from the
    /// beginning again, as for a device that went away and came back.
    fn between(size: &Size, before: &Counts, now: &Counts, passed: u64) -> Option<Sample> {
        if passed == 0 || passed >= TOO_FAR {
            return None;
        }
        // What the server never counted is not known, and one that began again makes no sample at all.
        let rate = |of: fn(&Counts) -> Option<u64>| match of(before).zip(of(now)) {
            Some((before, now)) => per_second(before, now, u128::from(passed) * 10).map(Some),
            None => Some(None),
        };
        Some(Sample {
            cpu: now.cpu(size)?.since(&before.cpu(size)?)?,
            memory: now.used(size)?,
            disk_read: rate(|counts| counts.disk_read)?,
            disk_written: rate(|counts| counts.disk_written)?,
            received: rate(|counts| counts.received)?,
            sent: rate(|counts| counts.sent)?,
            ..Sample::default()
        })
    }

    /// All GPUs together. Nothing while one of them says nothing, because the rest would look like all of them.
    fn gpu(&mut self) -> Option<Gpu> {
        let all = self.gpus().filter(|all| all.count > 0);
        self.known = self.gpus.len();
        let is_fresh = self.gpus.values().all(|(_, age)| *age < OLD);
        for (_, age) in self.gpus.values_mut() {
            *age += 1;
        }
        all.filter(|_| is_fresh).map(|all| Gpu {
            busy: all.busy,
            memory: all.memory.used,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::counters::Word;

    const KIB: u64 = 1024;

    fn read(text: &str) -> Counts {
        match Word::of(text) {
            Some(Word::Counts(counts, _)) => counts,
            other => panic!("{text}: {other:?}"),
        }
    }

    /// A reading at this moment of a server with one core. It works a quarter of the time, reads 1 MB and sends
    /// 200 kB in each second, and stands still in none of the numbers.
    fn at(hundredths: u64) -> Counts {
        with(hundredths, hundredths * 2000)
    }

    /// The same, when it has sent so many bytes until then.
    fn with(hundredths: u64, sent: u64) -> Counts {
        let text = format!(
            "s {}.{:02} {} 0 0 {} 0 0 0 0 600 {} 0 50 {}",
            hundredths / 100,
            hundredths % 100,
            hundredths / 4,
            hundredths - hundredths / 4,
            hundredths * 1_000_000 / 512 / 100,
            sent,
        );
        read(&text)
    }

    fn rates() -> Rates {
        let mut rates = Rates::default();
        let Some(Word::Size(size)) = Word::of("h 1 1000 whole") else {
            panic!("no size");
        };
        rates.has_size(size);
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
                let read = sample.disk_read.expect("counted");
                assert!((900_000..1_100_000).contains(&read), "{sample:?}");
                assert_eq!((sample.sent, sample.received), (Some(200_000), Some(0)));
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
        assert_eq!(rates.next(with(1100, 3), false), None);
        let sample = rates.next(with(1200, 5), false).expect("a sample");
        assert_eq!((sample.second, sample.seen, sample.sent), (2, 1, Some(2)));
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
            (next(&mut rates), rates.gpus().map(|all| all.count)),
            (None, Some(1))
        );
        says(&mut rates, 1, 100);
        assert_eq!(
            (
                next(&mut rates),
                rates.gpus().map(|all| (all.count, all.memory.total))
            ),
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
    fn no_gpu_is_a_zero_and_one_that_says_nothing_is_not() {
        let mut rates = rates();
        assert_eq!(rates.gpus(), None);
        rates.has_gpus(Gpus::None);
        assert_eq!(rates.gpus(), Some(GpuLook::NONE));
        assert_eq!(rates.next(at(1000), false), None);
        assert_eq!(rates.next(at(1100), false).expect("a sample").gpu, None);
        // The second one gives no numbers, so the first one alone would look like both.
        rates.has_gpu(0, OneGpu::default());
        rates.has_gpus(Gpus::Unread);
        let gpus = [1200, 1300].map(|time| rates.next(at(time), false).expect("a sample").gpu);
        assert_eq!((gpus, rates.gpus()), ([None, None], None));
    }

    #[test]
    fn what_is_not_counted_is_not_known_and_the_rest_is() {
        let mut rates = rates();
        let bare = |second: u64| read(&format!("s {second}.00 {second} 0 0 0 0 0 0 0 600 - - 7 -"));
        assert_eq!(rates.next(bare(10), false), None);
        let sample = rates.next(bare(11), false).expect("a sample");
        assert_eq!((sample.cpu, sample.memory), (1000, 400 * KIB));
        assert_eq!((sample.disk_read, sample.disk_written), (None, None));
        assert_eq!((sample.received, sample.sent), (Some(0), None));
    }
}
