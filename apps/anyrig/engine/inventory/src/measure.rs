//! What a sample tells about a server, in words and in numbers that can be drawn.

use anyrig_types::words::{bytes, count, span};
use jiff::SignedDuration;
use schemars::JsonSchema;
use serde::Serialize;

use crate::samples::{Amount, Gap, Percent, RunSamples, SampleView, Summary};

/// One of its numbers. Every face shows them in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Measure {
    Cpu,
    Memory,
    DiskRead,
    DiskWritten,
    Received,
    Sent,
    Gpu,
    GpuMemory,
}

impl Measure {
    pub const ALL: [Self; 8] = [
        Self::Cpu,
        Self::Memory,
        Self::DiskRead,
        Self::DiskWritten,
        Self::Received,
        Self::Sent,
        Self::Gpu,
        Self::GpuMemory,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Memory => "Memory",
            Self::DiskRead => "Read from disk",
            Self::DiskWritten => "Written to disk",
            Self::Received => "Received",
            Self::Sent => "Sent",
            Self::Gpu => "GPU",
            Self::GpuMemory => "GPU memory",
        }
    }

    /// Nothing when this one sample does not have it.
    #[expect(clippy::cast_precision_loss, reason = "a drawing needs no single byte")]
    pub const fn of(self, sample: &SampleView) -> Option<f64> {
        Some(match self {
            Self::Cpu => sample.cpu_percent,
            Self::Memory => sample.memory_bytes as f64,
            Self::DiskRead => sample.disk_read_bytes_per_second as f64,
            Self::DiskWritten => sample.disk_written_bytes_per_second as f64,
            Self::Received => sample.received_bytes_per_second as f64,
            Self::Sent => sample.sent_bytes_per_second as f64,
            Self::Gpu => return sample.gpu_percent,
            Self::GpuMemory => match sample.gpu_memory_bytes {
                Some(bytes) => bytes as f64,
                None => return None,
            },
        })
    }

    /// The most that there can be. Nothing for what has no such limit.
    #[expect(clippy::cast_precision_loss, reason = "a drawing needs no single byte")]
    pub fn most(self, all: &RunSamples) -> Option<f64> {
        match self {
            Self::Cpu | Self::Gpu => Some(100.0),
            Self::Memory => Some(all.memory_total_bytes as f64),
            Self::GpuMemory => all.gpu_memory_total_bytes.map(|bytes| bytes as f64),
            Self::DiskRead | Self::DiskWritten | Self::Received | Self::Sent => None,
        }
    }

    /// What the most is, in words.
    pub fn limit(self, all: &RunSamples) -> String {
        let of = |text: Option<String>| text.map_or_else(String::new, |text| format!("of {text}"));
        let some = |number: Option<u32>, one| of(number.map(|number| count(number as usize, one)));
        match self {
            Self::Cpu => some(all.cores, "core"),
            Self::Gpu => some(all.gpus, "GPU"),
            Self::Memory => of(Some(bytes(all.memory_total_bytes))),
            Self::GpuMemory => of(all.gpu_memory_total_bytes.map(bytes)),
            Self::DiskRead | Self::DiskWritten | Self::Received | Self::Sent => String::new(),
        }
    }

    /// The average and the highest of all samples, in words. Nothing when none has it.
    #[expect(clippy::cast_precision_loss, reason = "the words name three digits")]
    pub fn figures(self, summary: &Summary) -> Option<[String; 2]> {
        let share = |its: Percent| [its.average, its.highest];
        let amount = |its: Amount| [its.average as f64, its.highest as f64];
        let its = match self {
            Self::Cpu => share(summary.cpu_percent),
            Self::Memory => amount(summary.memory_bytes),
            Self::DiskRead => amount(summary.disk_read_bytes_per_second),
            Self::DiskWritten => amount(summary.disk_written_bytes_per_second),
            Self::Received => amount(summary.received_bytes_per_second),
            Self::Sent => amount(summary.sent_bytes_per_second),
            Self::Gpu => share(summary.gpu_percent?),
            Self::GpuMemory => amount(summary.gpu_memory_bytes?),
        };
        Some(its.map(|number| self.text(number)))
    }

    /// One of its numbers in words.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it was a count of bytes before"
    )]
    pub fn text(self, number: f64) -> String {
        match self {
            Self::Cpu | Self::Gpu => percent_text(number),
            Self::Memory | Self::GpuMemory => bytes(number as u64),
            Self::DiskRead | Self::DiskWritten | Self::Received | Self::Sent => {
                format!("{}/s", bytes(number as u64))
            }
        }
    }

    /// Where its chart ends at the top: the most that there can be, or the next round number above the highest.
    pub fn top(self, all: &RunSamples) -> f64 {
        self.most(all).unwrap_or_else(|| {
            let numbers = all.samples.iter().filter_map(|one| self.of(one));
            round(numbers.fold(0.0, f64::max))
        })
    }

    /// Its number in each of so many equal parts of the time, for a chart of that many columns. Nothing where
    /// nobody saw it: a part with a gap in it is a gap as a whole, so that no gap is too short to be seen.
    #[expect(clippy::cast_precision_loss, reason = "a drawing needs no single byte")]
    pub fn columns(self, all: &RunSamples, parts: usize) -> Vec<Option<f64>> {
        let parts = parts as u64;
        let long = u64::from(length(all));
        let column = |at: u64| {
            // Both sides are multiplied, so that no part begins between two numbers.
            let is_in = |from: u32, to: u32| {
                u64::from(from) * parts < (at + 1) * long && u64::from(to) * parts > at * long
            };
            let is_gap = |gap: &Gap| is_in(gap.after_second, gap.after_second + gap.seconds);
            if all.gaps.iter().any(is_gap) {
                return None;
            }
            let its = all.samples.iter().filter(|one| {
                let begin = one.second.saturating_sub(one.seen_seconds);
                is_in(begin, one.second)
            });
            let its: Vec<_> = its.filter_map(|one| self.of(one)).collect();
            // What is in use is the most of a time, and all else the average, as in a sample.
            match self {
                Self::Memory | Self::GpuMemory => its.into_iter().reduce(f64::max),
                _ if its.is_empty() => None,
                _ => Some(its.iter().sum::<f64>() / its.len() as f64),
            }
        };
        (0..parts).map(column).collect()
    }
}

/// How many seconds a chart shows, from the first one to the last that was seen or missed.
pub fn length(all: &RunSamples) -> u32 {
    let seen = all.samples.last().map_or(0, |one| one.second);
    let missed = all.gaps.last();
    seen.max(missed.map_or(0, |gap| gap.after_second + gap.seconds))
}

/// 1, 2 or 5 with zeros behind it, and not less than a kilobyte.
fn round(highest: f64) -> f64 {
    let mut unit = 1000.0;
    loop {
        for step in [1.0, 2.0, 5.0] {
            if unit * step >= highest {
                return unit * step;
            }
        }
        unit *= 10.0;
    }
}

fn percent_text(percent: f64) -> String {
    if percent > 0.0 && percent < 9.95 {
        format!("{percent:.1} %")
    } else {
        format!("{percent:.0} %")
    }
}

/// How the samples lie in time, in words.
pub fn rhythm(all: &RunSamples) -> String {
    let step = match all.step_seconds {
        1 => "one a second".to_owned(),
        step => format!("one for {}", span(SignedDuration::from_secs(step.into()))),
    };
    format!("{}, {step}", count(all.samples.len(), "sample"))
}

/// The times that nobody saw, in words. Nothing without one.
pub fn unseen(all: &RunSamples) -> Option<String> {
    let seconds: u32 = all.gaps.iter().map(|gap| gap.seconds).sum();
    let long = span(SignedDuration::from_secs(seconds.into()));
    let gaps = count(all.gaps.len(), "gap");
    (seconds > 0).then(|| format!("{long}, in {gaps}"))
}
