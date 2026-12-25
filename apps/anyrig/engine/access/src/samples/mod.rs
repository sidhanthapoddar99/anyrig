//! What a server does while a command runs on it: its CPU, memory, disks, network and GPUs, once a second.
//!
//! The server only reads and sends what its kernel has counted. What that means is worked out here, and kept in the
//! database with the run. A second that nobody saw has no sample.
//!
//! Nothing here ever changes how the command itself goes. Samples that cannot be kept are a word at its end.

mod rates;
pub(crate) mod there;

use anyrig_base::clock::Clock;
use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    record::{Body, Record},
    sample::{Sample, Sampled, put_together},
};

use rates::Rates;

use crate::counters::{Size, Word};

/// The most samples that one run keeps, which is one a second for two hours. A longer run puts two of them
/// together, then four, and so on. So a run of days still shows all of its time, in less than a megabyte.
const MOST: usize = 7200;
/// How many wait until they are written down together. A program that is killed loses no more than these.
const AT_ONCE: usize = 5;

/// What came of the samples that were asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sampling {
    /// How many are kept.
    pub count: usize,
    /// Why there are none, or not all of them.
    pub problem: Option<String>,
}

/// The samples of one run, while it runs.
pub(crate) struct Samples<'r> {
    store: &'r Store,
    clock: &'r dyn Clock,
    /// The record of the run. It says how its samples lie in time.
    record: &'r mut Record,
    rates: Rates,
    kept: Kept,
    /// The size of the server, which is the first thing that it says.
    size: Option<Size>,
    has_begun: bool,
}

/// The samples themselves.
struct Kept {
    most: usize,
    step: u32,
    /// Those that stand for a whole step.
    whole: Vec<Sample>,
    /// Those that wait for the rest of their step.
    parts: Vec<Sample>,
    /// How many of the whole ones the database has already.
    written: usize,
}

impl<'r> Samples<'r> {
    pub(crate) fn new(store: &'r Store, clock: &'r dyn Clock, record: &'r mut Record) -> Self {
        Self {
            store,
            clock,
            record,
            rates: Rates::default(),
            kept: Kept::new(MOST),
            size: None,
            has_begun: false,
        }
    }

    /// Takes one word of the script.
    pub(crate) fn take(&mut self, word: &str) {
        match Word::of(word) {
            Some(Word::Size(size)) => {
                self.rates.has_size(size);
                self.size = Some(size);
            }
            Some(Word::Gpus(word)) => self.rates.has_gpus(word),
            Some(Word::Gpu(index, one)) => self.rates.has_gpu(index, one),
            Some(Word::Counts(counts, is_last)) => {
                let sample = self.rates.next(counts, is_last);
                let is_news = self.describe();
                if let Some(sample) = sample {
                    self.kept.push(sample);
                }
                if is_news || self.kept.waiting() >= AT_ONCE {
                    // What cannot be written now is tried again with the next ones, and at the end.
                    let _ = self.write();
                }
            }
            None => {}
        }
    }

    /// Writes down what is left.
    pub(crate) fn end(mut self) -> Sampling {
        self.kept.end();
        let problem = match (self.write(), self.kept.whole.len()) {
            (Err(why), _) => Some(format!("not all samples could be kept. {}", why.message)),
            (Ok(()), 0) if self.has_begun => {
                Some("the command was over too soon for a sample".to_owned())
            }
            (Ok(()), 0) => {
                Some("the server does not say what it does, so there are no samples".to_owned())
            }
            _ => None,
        };
        Sampling {
            count: self.kept.written,
            problem,
        }
    }

    /// Says in the record what the samples are. True when that is new.
    fn describe(&mut self) -> bool {
        let (Some(size), Body::Run(run)) = (self.size, &mut self.record.body) else {
            return false;
        };
        self.has_begun = true;
        let before = run.sampled;
        let gpus = self.rates.gpus();
        let known = before.unwrap_or_else(|| Sampled {
            from: self.rates.begin(self.clock.now()),
            step: 1,
            cores: size.cores(),
            memory: size.memory(),
            is_of_the_host: size.is_of_the_host(),
            gpus: None,
            gpu_memory: None,
        });
        let its_memory = gpus.filter(|gpus| gpus.count > 0);
        run.sampled = Some(Sampled {
            gpus: gpus.map(|gpus| gpus.count).or(known.gpus),
            gpu_memory: its_memory
                .map(|gpus| gpus.memory.total)
                .or(known.gpu_memory),
            ..known
        });
        before != run.sampled
    }

    /// Everything in one change, so that nobody reads samples whose step is another one.
    fn write(&mut self) -> Result<(), Refusal> {
        let Body::Run(run) = &mut self.record.body else {
            return Ok(());
        };
        let Some(sampled) = &mut run.sampled else {
            return Ok(());
        };
        let step_before = std::mem::replace(&mut sampled.step, self.kept.step);
        let has_new_step = step_before != self.kept.step;
        let (record, kept) = (&*self.record, &self.kept);
        let written = self.store.write(|write| {
            if has_new_step || kept.written == 0 {
                write.remove_samples(&record.id)?;
                write.add_samples(&record.id, &kept.whole)?;
            } else {
                write.add_samples(&record.id, &kept.whole[kept.written..])?;
            }
            write.put(record)
        });
        match written {
            Ok(()) => self.kept.written = self.kept.whole.len(),
            // The record is written once more when the run ends. It has to fit what the database holds then.
            Err(why) => {
                if let Body::Run(run) = &mut self.record.body
                    && let Some(sampled) = &mut run.sampled
                {
                    sampled.step = step_before;
                }
                return Err(why);
            }
        }
        Ok(())
    }
}

impl Kept {
    const fn new(most: usize) -> Self {
        Self {
            most,
            step: 1,
            whole: Vec::new(),
            parts: Vec::new(),
            written: 0,
        }
    }

    const fn waiting(&self) -> usize {
        self.whole.len().saturating_sub(self.written)
    }

    fn push(&mut self, sample: Sample) {
        let step = |sample: &Sample| sample.second.div_ceil(self.step);
        if self
            .parts
            .last()
            .is_some_and(|last| step(last) != step(&sample))
        {
            self.close();
        }
        self.parts.push(sample);
        if sample.second.is_multiple_of(self.step) {
            self.close();
        }
    }

    /// Nothing more comes, so no part has to wait any longer.
    fn end(&mut self) {
        while !self.parts.is_empty() {
            self.close();
        }
    }

    /// Makes one of the parts, and of all of them half as many when there are too many.
    fn close(&mut self) {
        self.whole.extend(put_together(&self.parts, self.step));
        self.parts.clear();
        while self.whole.len() > self.most {
            self.step *= 2;
            self.whole = put_together(&self.whole, self.step);
            self.written = 0;
            // The last one may wait for its other half.
            if self.whole.last().is_some_and(|last| last.seen < self.step) {
                self.parts.extend(self.whole.pop());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use anyrig_base::{clock::SystemClock, home::Home, random};
    use anyrig_types::{
        id::NodeId,
        record::{RECORD_VERSION, Run},
        sample::gaps,
        server::Account,
    };
    use jiff::Timestamp;

    use super::*;

    fn sample(second: u32) -> Sample {
        Sample {
            second,
            seen: 1,
            cpu: 100 + second % 2 * 100,
            memory: second.into(),
            ..Sample::default()
        }
    }

    #[test]
    fn a_run_of_days_keeps_all_of_its_time_in_as_many_samples_as_one_of_an_hour() {
        let mut kept = Kept::new(100);
        // Nobody saw the seconds from 5001 to 6000.
        for second in (1..=5000).chain(6001..=20_000) {
            kept.push(sample(second));
            assert!(kept.whole.len() <= 100, "{second}");
        }
        kept.end();
        assert_eq!(kept.step, 256);
        let samples = &kept.whole;
        assert_eq!(samples.last().map(|last| last.second), Some(20_224));
        assert_eq!(samples.iter().map(|one| one.seen).sum::<u32>(), 19_000);
        assert_eq!(gaps(samples, 256), [(5120, 5888)]);
        // The average of all, and the most of what was in use.
        assert!(
            samples
                .iter()
                .all(|one| one.cpu == 150 || one.seen % 2 == 1),
            "{samples:?}"
        );
        assert_eq!(samples[0].memory, 256);
    }

    #[test]
    fn a_run_that_ends_in_the_middle_of_a_step_loses_nothing() {
        for last in 1..60 {
            let mut kept = Kept::new(8);
            (1..=last).for_each(|second| kept.push(sample(second)));
            kept.end();
            assert!(kept.whole.len() <= 8, "{last}");
            assert_eq!(kept.whole.iter().map(|one| one.seen).sum::<u32>(), last);
            let ends: Vec<_> = kept.whole.iter().map(|one| one.second).collect();
            let step = usize::try_from(kept.step).expect("small");
            let all = (kept.step..=last.next_multiple_of(kept.step)).step_by(step);
            assert_eq!(ends, all.collect::<Vec<_>>(), "{last}");
        }
    }

    fn run(home: &Home) -> (Store, Record) {
        let store = Store::open(home).expect("a database");
        let (now, node) = (Timestamp::now(), NodeId::from_key_hash(&[7; 32]));
        let id = random::record_id(now).expect("an ID");
        let record = Record {
            version: RECORD_VERSION,
            id: id.clone(),
            owner: node.clone(),
            requester: node,
            name: "make".to_owned(),
            description: String::new(),
            project: None,
            account: Account {
                provider: "fake".into(),
                profile: "test".into(),
                account_id: "1".into(),
            },
            labels: Default::default(),
            created_at: now,
            changed_at: now,
            body: Body::Run(Run::new(id, vec!["make".to_owned()])),
        };
        store.write(|write| write.put(&record)).expect("written");
        (store, record)
    }

    /// What the script would say after this many seconds.
    fn word(second: u64) -> String {
        format!(
            "s {}.00 {second} 0 0 {second} 0 0 0 0 50 0 0 0 0",
            100 + second
        )
    }

    fn sampled(store: &Store, record: &Record) -> Option<Sampled> {
        let Some(anyrig_store::Row::Sound(record)) = store.get(&record.id).expect("read") else {
            panic!("no record");
        };
        match record.body {
            Body::Run(run) => run.sampled,
            _ => None,
        }
    }

    #[test]
    fn samples_are_there_while_the_command_still_runs() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let (store, mut record) = run(&home);
        let id = record.clone();
        let mut samples = Samples::new(&store, &SystemClock, &mut record);
        samples.take("h 4 100 whole");
        samples.take(&word(0));
        let known = sampled(&store, &id).expect("said at once");
        assert_eq!(
            (known.step, known.cores, known.memory),
            (1, Some(4), 100 * 1024)
        );
        (1..=7).for_each(|second| samples.take(&word(second)));
        assert_eq!(store.samples(&id.id).expect("read").len(), 5);
        samples.take("g 0, 5, 10, 20");
        (8..=9).for_each(|second| samples.take(&word(second)));
        assert_eq!(sampled(&store, &id).expect("there").gpus, Some(1));
        let done = samples.end();
        assert_eq!((done.count, done.problem), (9, None));
        let all = store.samples(&id.id).expect("read");
        assert_eq!(
            all.iter().map(|one| one.second).collect::<Vec<_>>(),
            (1..=9).collect::<Vec<_>>()
        );
        assert!(
            all.iter()
                .all(|one| one.cpu == 500 && one.memory == 50 * 1024)
        );
        assert_eq!(all.iter().filter(|one| one.gpu.is_some()).count(), 1);
    }

    /// The database holds either the old samples with the old step or the new ones with the new step.
    #[test]
    fn a_longer_step_replaces_what_is_there_in_one_change() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let (store, mut record) = run(&home);
        let id = record.clone();
        let mut samples = Samples::new(&store, &SystemClock, &mut record);
        samples.kept = Kept::new(6);
        samples.take("h 4 100 whole");
        for second in 0..=40 {
            samples.take(&word(second));
            let step = sampled(&store, &id).expect("there").step;
            let there = store.samples(&id.id).expect("read");
            assert!(there.len() <= 6 && there.iter().all(|one| one.second.is_multiple_of(step)));
            assert_eq!(gaps(&there, step), []);
        }
        assert_eq!(samples.end().count, 5);
        assert_eq!(sampled(&store, &id).expect("there").step, 8);
    }

    #[test]
    fn why_there_is_no_sample_is_said() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let (store, mut record) = run(&home);
        let id = record.clone();
        let mut end = |words: &[&str]| {
            let mut samples = Samples::new(&store, &SystemClock, &mut record);
            words.iter().for_each(|word| samples.take(word));
            let done = samples.end();
            (done.count, done.problem.unwrap_or_default())
        };
        let (count, problem) = end(&[]);
        assert_eq!(
            (count, problem.contains("does not say")),
            (0, true),
            "{problem}"
        );
        assert_eq!(sampled(&store, &id), None);
        let (count, problem) = end(&["h 4 100 whole", &word(0)]);
        assert_eq!(
            (count, problem.contains("too soon")),
            (0, true),
            "{problem}"
        );
        // Somebody else wrote where these samples belong.
        let mut samples = Samples::new(&store, &SystemClock, &mut record);
        samples.take("h 4 100 whole");
        (0..=5).for_each(|second| samples.take(&word(second)));
        store
            .write(|write| write.add_samples(&id.id, &[sample(8)]))
            .expect("written");
        (6..=20).for_each(|second| samples.take(&word(second)));
        let done = samples.end();
        assert_eq!(done.count, 5);
        assert!(
            done.problem
                .is_some_and(|why| why.contains("could be kept"))
        );
    }
}
