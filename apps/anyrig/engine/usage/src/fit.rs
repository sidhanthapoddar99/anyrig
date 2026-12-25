//! Whether the machine fitted what a run used, and what would have been enough.

use anyrig_types::used::RunUse;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{idle::QUIET, run_use::FULL};

/// A run shorter than this says little about the next one.
const SHORT: u64 = 300;
/// Hundredths of its time that have to be seen.
const SEEN: u64 = 90;
/// A quarter on top of what was used, because the next run is seldom exactly the same.
const MORE: (u64, u64) = (5, 4);
/// Hundredths of the memory from which on it counts as full.
const MEMORY_FULL: u64 = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// Half of it, or less, would have done.
    Smaller,
    Right,
    /// It was full.
    Bigger,
    CannotTell,
}

/// What a machine needs for a run. A part that nobody saw needs all that the machine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Needs {
    pub cpus: u32,
    pub memory_mib: u64,
    pub gpus: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fit {
    pub verdict: Verdict,
    /// Nothing when nobody can tell.
    pub needs: Option<Needs>,
    /// Why nobody can tell, or which part of it nobody saw.
    pub not_known: Vec<String>,
    /// Whether the CPU or the memory was full.
    pub cpu_full: bool,
    pub memory_full: bool,
}

/// How large the machine was. Without one of these there is nothing to compare with.
struct Machine {
    cpus: u32,
    memory_mib: u64,
    gpus: u32,
}

pub fn fit(used: &RunUse) -> Fit {
    let none = |why: Vec<String>| Fit {
        verdict: Verdict::CannotTell,
        needs: None,
        not_known: why,
        cpu_full: false,
        memory_full: false,
    };
    let mut why = doubts(used);
    let Some(machine) = Machine::of(used) else {
        if why.is_empty() {
            why.push("Nobody saw how large the machine was.".to_owned());
        }
        return none(why);
    };
    if !why.is_empty() {
        return none(why);
    }
    let cpu_full = used
        .cores_p95
        .is_some_and(|cores| cores > u64::from(machine.cpus) * u64::from(FULL));
    let memory_full = used.memory_peak_mib.is_some_and(|peak| {
        u128::from(peak) * 100 > u128::from(machine.memory_mib) * u128::from(MEMORY_FULL)
    });
    if cpu_full || memory_full {
        let twice = |is_full: bool| if is_full { 2 } else { 1 };
        return Fit {
            verdict: Verdict::Bigger,
            needs: Some(Needs {
                cpus: machine.cpus.saturating_mul(twice(cpu_full)),
                memory_mib: machine.memory_mib.saturating_mul(twice(memory_full).into()),
                gpus: machine.gpus,
            }),
            not_known: Vec::new(),
            cpu_full,
            memory_full,
        };
    }
    if !used.every_second {
        // A program that runs out of memory dies, so a peak that nobody saw must not be advised away.
        return none(vec![
            "Only a look now and then was kept of this run, and nobody saw what it needed between two of them. \
             With --sample every second of it is kept."
                .to_owned(),
        ]);
    }
    let (needs, not_known) = needs(used, &machine);
    let is_half = needs.cpus <= machine.cpus / 2
        || needs.memory_mib <= machine.memory_mib / 2
        || (machine.gpus > 0 && needs.gpus <= machine.gpus / 2);
    Fit {
        verdict: if is_half {
            Verdict::Smaller
        } else {
            Verdict::Right
        },
        needs: Some(needs),
        not_known,
        cpu_full,
        memory_full,
    }
}

/// Why the numbers of a run say nothing about the next one.
fn doubts(used: &RunUse) -> Vec<String> {
    let mut why = Vec::new();
    if used.seconds < SHORT {
        why.push("It ran for less than 5 minutes, which says little.".to_owned());
    }
    if used.seconds_seen.saturating_mul(100) < used.seconds.saturating_mul(SEEN) {
        why.push(match used.seconds_seen {
            0 => "Nobody looked at the server while it ran.".to_owned(),
            seen => format!(
                "Only {} percent of its time were seen.",
                seen * 100 / used.seconds.max(1)
            ),
        });
    }
    if !used.alone {
        why.push(
            "Another command ran on the server at the same time, so the numbers belong to both."
                .to_owned(),
        );
    }
    why
}

impl Machine {
    fn of(used: &RunUse) -> Option<Self> {
        Some(Self {
            cpus: used.machine.cpus?,
            memory_mib: used.machine.memory_mib?,
            gpus: used
                .gpus
                .or(used.machine.gpus.as_ref().map(|gpus| gpus.count))?,
        })
    }
}

/// With a quarter on top, and never more than the machine had, because that was enough.
fn needs(used: &RunUse, machine: &Machine) -> (Needs, Vec<String>) {
    let more = |number: u64| number.saturating_mul(MORE.0).div_ceil(MORE.1);
    let mut not_known = Vec::new();
    let mut unseen = |what: &str| not_known.push(format!("Nobody saw {what}."));
    let cpus = match used.cores_p95 {
        Some(cores) => u32::try_from(more(cores).div_ceil(1000)).unwrap_or(machine.cpus),
        None => {
            unseen("what its CPU did");
            machine.cpus
        }
    };
    // The highest counts here and not most of the time, for the same reason as above.
    let memory = used.memory_peak_mib.map(more).unwrap_or_else(|| {
        unseen("how much memory it used");
        machine.memory_mib
    });
    let gpus = match (machine.gpus, used.gpu_p95.zip(used.gpu_memory_peak_mib)) {
        (0, _) => 0,
        (has, None) => {
            unseen("what its GPU did");
            has
        }
        (_, Some((busy, _))) if busy < QUIET => 0,
        (has, Some((busy, memory))) => {
            let by_work = more(u64::from(has) * u64::from(busy)).div_ceil(1000);
            let each = used.machine.gpus.as_ref().and_then(|gpus| gpus.memory_mib);
            // Without the memory of one of them nobody can tell how many hold it.
            let by_memory = each
                .filter(|each| *each > 0)
                .map_or(u64::from(has), |each| more(memory).div_ceil(each));
            u32::try_from(by_work.max(by_memory)).unwrap_or(has)
        }
    };
    let needs = Needs {
        cpus: cpus.clamp(1, machine.cpus.max(1)),
        memory_mib: memory.clamp(1, machine.memory_mib.max(1)),
        gpus: gpus.min(machine.gpus),
    };
    (needs, not_known)
}

#[cfg(test)]
pub(crate) mod tests;
