//! `anyrig samples`: what a server did while a command ran on it.

use anyrig_inventory::{
    measure::{Measure, rhythm},
    samples::{Gap, RunSamples, SampleView},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::EndedBy,
    words::{Times, span},
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    output::{Answer, Output},
    table::{facts, table},
};

#[derive(Debug, clap::Args)]
pub(crate) struct Samples {
    /// The run, by its ID. The default is the last one that has samples
    #[arg(value_name = "RUN")]
    run: Option<RecordId>,
    /// Every sample as a line of CSV, for a table or a script. A second that nobody saw has a line with empty
    /// fields
    #[arg(long)]
    csv: bool,
}

/// What a server did while a command ran on it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(transparent)]
pub(crate) struct Sampled {
    all: RunSamples,
    #[serde(skip)]
    times: Times,
}

pub(crate) fn run(samples: &Samples, output: Output) -> Result<(), Refusal> {
    if samples.csv && output.json {
        return Err(Refusal::new(
            Cause::Usage,
            "An answer is either JSON or CSV",
            "Leave out --json or --csv",
        ));
    }
    let inventory = super::inventory()?;
    let times = super::times(inventory.home());
    let all = inventory.samples(samples.run.as_ref(), None)?;
    if samples.csv {
        output.print(&csv(&all));
        return Ok(());
    }
    output.answer(&Sampled { all, times })
}

/// The heads of the fields that tell what the server did. The JSON answer calls them the same.
const FIELDS: [&str; 11] = [
    "at",
    "second",
    "seen_seconds",
    "cpu_percent",
    "memory_bytes",
    "disk_read_bytes_per_second",
    "disk_written_bytes_per_second",
    "received_bytes_per_second",
    "sent_bytes_per_second",
    "gpu_percent",
    "gpu_memory_bytes",
];

/// No field ever holds a comma or a quote, so none has to be quoted.
fn csv(all: &RunSamples) -> String {
    let mut lines: Vec<(u32, [String; FIELDS.len()])> = all.samples.iter().map(line).collect();
    lines.extend(all.gaps.iter().flat_map(|gap| empty(gap, all)));
    lines.sort_by_key(|(second, _)| *second);
    let head = FIELDS.join(",") + "\n";
    lines
        .iter()
        .fold(head, |text, (_, line)| text + &line.join(",") + "\n")
}

/// What is not known is an empty field and never a zero.
fn or_empty(number: Option<impl ToString>) -> String {
    number.map_or_else(String::new, |its| its.to_string())
}

fn line(one: &SampleView) -> (u32, [String; FIELDS.len()]) {
    let line = [
        one.at.to_string(),
        one.second.to_string(),
        one.seen_seconds.to_string(),
        one.cpu_percent.to_string(),
        one.memory_bytes.to_string(),
        or_empty(one.disk_read_bytes_per_second),
        or_empty(one.disk_written_bytes_per_second),
        or_empty(one.received_bytes_per_second),
        or_empty(one.sent_bytes_per_second),
        or_empty(one.gpu_percent),
        or_empty(one.gpu_memory_bytes),
    ];
    (one.second, line)
}

/// One line for each sample that is missing.
fn empty(gap: &Gap, all: &RunSamples) -> impl Iterator<Item = (u32, [String; FIELDS.len()])> {
    let (from, step) = (all.from, all.step_seconds);
    let last = gap.after_second + gap.seconds;
    let seconds = (gap.after_second + step..=last).step_by(step as usize);
    seconds.map(move |second| {
        let mut line = [const { String::new() }; FIELDS.len()];
        line[0] = at(from, second).to_string();
        line[1] = second.to_string();
        line[2] = "0".to_owned();
        (second, line)
    })
}

fn at(from: Timestamp, second: u32) -> Timestamp {
    from + SignedDuration::from_secs(second.into())
}

impl Answer for Sampled {
    fn text(&self) -> String {
        let (all, times) = (&self.all, &self.times);
        let server = all
            .server_name
            .clone()
            .unwrap_or_else(|| all.server.to_string());
        let ended = match all.ended_at {
            None if all.may_still_run => "may still run".to_owned(),
            None => "still going".to_owned(),
            Some(_) if all.ended_by.is_some_and(EndedBy::was_not_seen) => {
                "and nobody saw when it ended".to_owned()
            }
            Some(end) => format!("ran for {}", span(end.duration_since(all.started_at))),
        };
        let mut text = facts(&[
            ("Command", all.command.join(" ")),
            ("Server", server),
            (
                "Started",
                format!("{}, {ended}", times.whole(all.started_at)),
            ),
            ("Samples", rhythm(all)),
            ("Run", all.run.to_string()),
        ]);
        let Some(summary) = &all.summary else {
            return text + "\nThe first sample is not here yet.\n";
        };
        let row = |one: Measure| {
            let [average, highest] = one.figures(summary)?;
            Some([one.title().to_owned(), average, highest, one.limit(all)])
        };
        let rows: Vec<_> = Measure::ALL.into_iter().filter_map(row).collect();
        let columns = [
            ("", false),
            ("Average", true),
            ("Highest", true),
            ("", false),
        ];
        text += &format!("\n{}", table(columns, &rows));
        if !all.gaps.is_empty() {
            text += "\nNobody saw what it did:\n";
        }
        for gap in &all.gaps {
            let long = span(gap.to.duration_since(gap.from));
            let from = times.when(gap.from, all.started_at);
            text += &format!("  from {from}, for {long}\n");
        }
        for what in &all.not_known {
            text += &format!("\nNot known: {what}\n");
        }
        text
    }
}
