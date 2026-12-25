//! What a server did while a command ran on it, as every face shows it.

use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{Body, EndedBy, Record, Run},
    sample::{KEPT_FOR, Sample, Sampled, gaps, mean, put_together},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::Inventory;

/// What a server did while a command ran on it.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct RunSamples {
    pub run: RecordId,
    pub server: RecordId,
    pub server_name: Option<String>,
    pub command: Vec<String>,
    #[schemars(with = "String")]
    pub started_at: Timestamp,
    #[schemars(with = "Option<String>")]
    pub ended_at: Option<Timestamp>,
    /// Why it ended, when it did not end by itself.
    pub ended_by: Option<EndedBy>,
    /// Nobody follows it any more, and it may still run on the person's own server.
    pub may_still_run: bool,
    /// The moment that the seconds below are counted from, by the clock of this computer.
    #[schemars(with = "String")]
    pub from: Timestamp,
    /// How many seconds one sample stands for. One, and more for a run of hours.
    pub step_seconds: u32,
    /// Nothing when the server did not say it.
    pub cores: Option<u32>,
    pub memory_total_bytes: u64,
    /// How many GPUs it has, and 0 for none. Nothing when nobody can tell.
    pub gpus: Option<u32>,
    /// Of all of them together. Nothing without one.
    pub gpu_memory_total_bytes: Option<u64>,
    /// Nothing while there is no sample yet.
    pub summary: Option<Summary>,
    /// First to last. A second that nobody saw is in none of them.
    pub samples: Vec<SampleView>,
    /// The times that nobody saw.
    pub gaps: Vec<Gap>,
    /// What the server does not say, in sentences. Nothing in its place is a zero.
    pub not_known: Vec<String>,
}

/// What a server did in one second, or in one step of a long run. What is in use is then the most of that time,
/// and all else the average.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub struct SampleView {
    /// The end of the time that it stands for.
    #[schemars(with = "String")]
    pub at: Timestamp,
    pub second: u32,
    /// How many seconds of its time were seen.
    pub seen_seconds: u32,
    /// Of all cores together, so it is never more than 100.
    pub cpu_percent: f64,
    pub memory_bytes: u64,
    /// Nothing for what the server does not count, here and in the next three.
    pub disk_read_bytes_per_second: Option<u64>,
    pub disk_written_bytes_per_second: Option<u64>,
    pub received_bytes_per_second: Option<u64>,
    pub sent_bytes_per_second: Option<u64>,
    /// Of all GPUs together. Nothing without one, and when one of them did not answer.
    pub gpu_percent: Option<f64>,
    pub gpu_memory_bytes: Option<u64>,
}

/// A time of a run that nobody saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Gap {
    #[schemars(with = "String")]
    pub from: Timestamp,
    #[schemars(with = "String")]
    pub to: Timestamp,
    /// The last second that was seen before it.
    pub after_second: u32,
    pub seconds: u32,
}

/// All samples of a run together.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub struct Summary {
    pub cpu_percent: Percent,
    pub memory_bytes: Amount,
    pub disk_read_bytes_per_second: Option<Amount>,
    pub disk_written_bytes_per_second: Option<Amount>,
    pub received_bytes_per_second: Option<Amount>,
    pub sent_bytes_per_second: Option<Amount>,
    pub gpu_percent: Option<Percent>,
    pub gpu_memory_bytes: Option<Amount>,
}

/// The highest is that of one sample.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub struct Percent {
    pub average: f64,
    pub highest: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Amount {
    pub average: u64,
    pub highest: u64,
}

/// No chart is wider than this many samples, so a screen asks for no more of a run of hours.
pub const DRAWN: usize = 600;

/// A run whose last sample is older than this many seconds and two steps, when it ended, was not seen to its end.
/// The two clocks are not the same, and the last word of the server takes a moment.
const LATE: u32 = 3;

impl Inventory {
    /// The samples of this run, or of the last one that has some. With `most` there are no more than that, and each
    /// stands for a longer time. The summary stays the same.
    pub fn samples(
        &self,
        run: Option<&RecordId>,
        most: Option<usize>,
    ) -> Result<RunSamples, Refusal> {
        let store = Store::open(&self.home)?;
        let record = match run {
            Some(id) => self.run(&store, id)?,
            None => last(&store)?,
        };
        let Body::Run(run) = &record.body else {
            return Err(no_run(&record.id));
        };
        let Some(sampled) = run.sampled else {
            return Err(without(&record, run, self.clock.now()));
        };
        let mut samples = store.samples(&record.id)?;
        // The figures are those of the samples that were kept, however few of them are asked for.
        let summary = summary(&samples);
        let mut step = sampled.step;
        while most.is_some_and(|most| samples.len() > most.max(1)) {
            step *= 2;
            samples = put_together(&samples, step);
        }
        let server = match store.get(&run.server)? {
            Some(Row::Sound(server)) => Some(server.name),
            _ => None,
        };
        let sampled = Sampled { step, ..sampled };
        let all = view(&record, run, server, sampled, &samples);
        Ok(RunSamples { summary, ..all })
    }

    fn run(&self, store: &Store, id: &RecordId) -> Result<Record, Refusal> {
        match store.get(id)? {
            Some(Row::Sound(record)) => Ok(*record),
            Some(Row::Damaged(_)) => Err(Refusal::new(
                Cause::RecordDamaged,
                format!("The record of run {id} cannot be read"),
                "See what is wrong: anyrig status",
            )),
            None => Err(no_run(id)),
        }
    }
}

fn without(record: &Record, run: &Run, now: Timestamp) -> Refusal {
    let id = &record.id;
    let end = run.ended_at.or(run.lost_at);
    let fix = if end.is_some_and(|end| now.duration_since(end) >= KEPT_FOR) {
        let days = KEPT_FOR.as_hours() / 24;
        format!("Samples are kept for {days} days. What the run used stays: anyrig usage {id}")
    } else {
        "They are kept when the command is run with --sample".to_owned()
    };
    Refusal::new(Cause::NotFound, format!("Run {id} has no samples"), fix)
}

fn no_run(id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::NotFound,
        format!("There is no run {id} here"),
        "See the runs with their IDs: anyrig history",
    )
}

/// The newest run that has samples.
fn last(store: &Store) -> Result<Record, Refusal> {
    let records = store.list(false)?.sound.into_iter();
    let sampled =
        records.filter(|record| matches!(&record.body, Body::Run(run) if run.sampled.is_some()));
    sampled
        .max_by_key(|record| record.created_at)
        .ok_or_else(|| {
            Refusal::new(
                Cause::NotFound,
                "No run here has samples",
                "They are kept when a command is run with --sample",
            )
        })
}

fn view(
    record: &Record,
    run: &Run,
    server_name: Option<String>,
    sampled: Sampled,
    samples: &[Sample],
) -> RunSamples {
    let mut gaps = gaps(samples, sampled.step);
    gaps.extend(unseen_end(run, &sampled, samples));
    let gap = |(from, to): (u32, u32)| Gap {
        from: sampled.at(from),
        to: sampled.at(to),
        after_second: from,
        seconds: to - from,
    };
    RunSamples {
        run: record.id.clone(),
        server: run.server.clone(),
        server_name,
        command: run.command.clone(),
        started_at: record.created_at,
        ended_at: run.ended_at,
        ended_by: run.ended_by,
        may_still_run: run.ended_at.is_none() && run.lost_at.is_some(),
        from: sampled.from,
        step_seconds: sampled.step,
        cores: sampled.cores,
        memory_total_bytes: sampled.memory,
        gpus: sampled.gpus,
        gpu_memory_total_bytes: sampled.gpu_memory,
        summary: None,
        samples: samples.iter().map(|one| sample(one, &sampled)).collect(),
        gaps: gaps.into_iter().map(gap).collect(),
        not_known: not_known(&sampled, samples),
    }
}

/// What the server does not say of itself. Nothing before the first sample.
fn not_known(sampled: &Sampled, samples: &[Sample]) -> Vec<String> {
    let mut all = Vec::new();
    if samples.is_empty() {
        return all;
    }
    if sampled.is_of_the_host {
        all.push(
            "It is a container that does not say which share of its host it may use, so these are the numbers of \
             the whole host."
                .to_owned(),
        );
    }
    let mut add = |is_known: bool, what: &str| {
        if !is_known {
            all.push(format!("It does not say {what}."));
        }
    };
    let any = |of: fn(&Sample) -> bool| samples.iter().any(of);
    add(
        any(|one| one.disk_read.is_some() && one.disk_written.is_some()),
        "what its disks read and write",
    );
    add(
        any(|one| one.received.is_some() && one.sent.is_some()),
        "what goes over its network",
    );
    add(
        sampled.gpus.is_some(),
        "what its GPU does, or whether it has one",
    );
    all
}

/// The time between the last sample and the end of a run that nobody saw to its end. For one on an own server it
/// goes to when anyrig lost sight of it, because nobody knows more.
fn unseen_end(run: &Run, sampled: &Sampled, samples: &[Sample]) -> Option<(u32, u32)> {
    let last = samples.last()?.second;
    let end = run
        .lost_at
        .or(run.ended_at)?
        .duration_since(sampled.from)
        .as_secs();
    let end = u32::try_from(end).ok()?;
    (end > last.saturating_add(sampled.step * 2 + LATE)).then_some((last, end))
}

fn percent(thousandths: u32) -> f64 {
    f64::from(thousandths) / 10.0
}

fn sample(one: &Sample, sampled: &Sampled) -> SampleView {
    SampleView {
        at: sampled.at(one.second),
        second: one.second,
        seen_seconds: one.seen,
        cpu_percent: percent(one.cpu),
        memory_bytes: one.memory,
        disk_read_bytes_per_second: one.disk_read,
        disk_written_bytes_per_second: one.disk_written,
        received_bytes_per_second: one.received,
        sent_bytes_per_second: one.sent,
        gpu_percent: one.gpu.map(|gpu| percent(gpu.busy)),
        gpu_memory_bytes: one.gpu.map(|gpu| gpu.memory),
    }
}

/// Nothing without a sample. The GPUs only count while they were seen.
fn summary(samples: &[Sample]) -> Option<Summary> {
    let amount = |of: fn(&Sample) -> Option<u64>| {
        Some(Amount {
            average: mean(Sample::weighted(samples, of))?,
            highest: samples.iter().filter_map(of).max()?,
        })
    };
    let share = |of: fn(&Sample) -> Option<u64>| {
        let its = amount(of)?;
        Some(Percent {
            average: percent(u32::try_from(its.average).ok()?),
            highest: percent(u32::try_from(its.highest).ok()?),
        })
    };
    Some(Summary {
        cpu_percent: share(|one| Some(one.cpu.into()))?,
        memory_bytes: amount(|one| Some(one.memory))?,
        disk_read_bytes_per_second: amount(|one| one.disk_read),
        disk_written_bytes_per_second: amount(|one| one.disk_written),
        received_bytes_per_second: amount(|one| one.received),
        sent_bytes_per_second: amount(|one| one.sent),
        gpu_percent: share(|one| Some(one.gpu?.busy.into())),
        gpu_memory_bytes: amount(|one| Some(one.gpu?.memory)),
    })
}
