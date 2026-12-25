//! The advice in words, and the amounts as the commands take them.

use anyrig_types::{
    specs::{NOT_KNOWN, Specs},
    units,
    used::RunUse,
};
use jiff::SignedDuration;

use super::{GIB, Says};
use crate::fit::Needs;

impl Says<'_> {
    /// Such as "It used 2.4 of 16 cores and 9 of 64 GiB. The GPU was not used."
    pub(super) fn what_it_used(&self) -> String {
        let used = self.used;
        let machine = &used.machine;
        let mut parts = Vec::new();
        if let Some((cores, has)) = used.cores_p95.zip(machine.cpus) {
            parts.push(format!("{} of {has} cores", tenths(cores)));
        }
        if used.memory_peak_mib.is_some() {
            parts.push(format!(
                "{} of {}",
                memory(used.memory_peak_mib),
                memory(machine.memory_mib)
            ));
        }
        let gpus = used.gpus.unwrap_or_default();
        if gpus > 0
            && let Some(busy) = used
                .gpu_p95
                .filter(|_| self.its.needs.is_some_and(|its| its.gpus > 0))
        {
            let whose = if gpus == 1 {
                "its GPU".to_owned()
            } else {
                format!("its {gpus} GPUs")
            };
            parts.push(format!("{} percent of {whose}", busy / 10));
        }
        let mut text = match parts.as_slice() {
            [] => String::new(),
            [one] => format!("It used {one}."),
            [first @ .., last] => format!("It used {} and {last}.", first.join(", ")),
        };
        if gpus > 0 && self.its.needs.is_some_and(|its| its.gpus == 0) {
            text += " The GPU was not used.";
        }
        text
    }

    pub(super) fn of_how_many(&self, runs: usize) -> String {
        if runs == 1 {
            return String::new();
        }
        format!(" The last {runs} runs of this command count together.")
    }

    /// Such as "4 cores and 10 GiB".
    pub(super) fn enough(&self) -> String {
        let gpus = match self.needs.gpus {
            0 => String::new(),
            1 => ", with 1 GPU of the same model,".to_owned(),
            many => format!(", with {many} GPUs of the same model,"),
        };
        let cores = if self.needs.cpus == 1 {
            "core"
        } else {
            "cores"
        };
        format!(
            "{} {cores} and {}{gpus}",
            self.needs.cpus,
            memory(Some(self.needs.memory_mib))
        )
    }
}

impl Needs {
    /// As the commands take it.
    pub(super) fn words(&self) -> String {
        let memory = if self.memory_mib.is_multiple_of(GIB) {
            format!("{}G", self.memory_mib / GIB)
        } else {
            format!("{}M", self.memory_mib)
        };
        let gpus = match self.gpus {
            0 => String::new(),
            count => format!(",gpu={count}"),
        };
        format!("cpus={},mem={memory}{gpus}", self.cpus)
    }
}

pub(super) fn seconds(seconds: u64) -> SignedDuration {
    SignedDuration::from_secs(i64::try_from(seconds).unwrap_or(i64::MAX))
}

/// Thousandths of a core as `2.4`, rounded up.
pub(crate) fn tenths(cores: u64) -> String {
    let tenths = cores.div_ceil(100);
    match tenths % 10 {
        0 => (tenths / 10).to_string(),
        part => format!("{}.{part}", tenths / 10),
    }
}

/// Such as `9.5 GiB`.
pub(crate) fn memory(mib: Option<u64>) -> String {
    Specs {
        memory_mib: mib,
        ..Specs::default()
    }
    .memory_text()
}

/// What the server cost while a run was on it, with the units where its account pays in those.
pub(crate) fn cost_text(used: &RunUse) -> String {
    let Some(cost) = used.cost else {
        return NOT_KNOWN.to_owned();
    };
    let own = used.own_price.as_ref();
    let time = used.ended_at.duration_since(used.started_at);
    units::spent(cost, own, own.and_then(|own| own.for_time(time)))
}
