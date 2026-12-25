//! What one run used, summed up out of everything that was seen of it.

use anyrig_types::{
    record::{Record, Run},
    server::Server,
    specs::{Gpus, Specs},
    used::RunUse,
};
use jiff::Timestamp;

use crate::seconds::{Part, Seen};

const MIB: u64 = 1024 * 1024;
/// Thousandths of all cores from which on the CPU counts as full. The last few go to the system itself.
pub const FULL: u32 = 950;

/// The run, the server that it ran on, and what stands around it.
pub struct Ran<'a> {
    pub record: &'a Record,
    pub run: &'a Run,
    pub ended_at: Timestamp,
    pub on: &'a Record,
    pub server: &'a Server,
    /// Whether no other run was open on the server meanwhile.
    pub alone: bool,
}

/// Sums it up. What nobody saw stays nothing.
pub fn sum_up(ran: &Ran<'_>, seen: Option<&Seen>) -> RunUse {
    let nothing = Seen::default();
    let seen = seen.unwrap_or(&nothing);
    let parts = &seen.parts;
    let time = ran.ended_at.duration_since(ran.record.created_at);
    let seconds = u64::try_from(time.as_secs()).unwrap_or_default();
    let seen_millis: u64 = parts.iter().map(|part| part.millis).sum();
    // Thousandths of a core out of thousandths of all of them.
    let cores = |share: Option<u64>| Some(share? * u64::from(seen.cores?));
    let cpu = |part: &Part| part.cpu.map(u64::from);
    let gpu = |part: &Part| part.gpu.map(|(busy, _)| u64::from(busy));
    let small = |share: Option<u64>| share.and_then(|share| u32::try_from(share).ok());
    RunUse {
        run: ran.record.id.clone(),
        server: ran.on.id.clone(),
        project: ran.record.project.clone(),
        command: ran.run.command.clone(),
        started_at: ran.record.created_at,
        ended_at: ran.ended_at,
        seconds,
        seconds_seen: (seen_millis.div_ceil(1000)).min(seconds),
        every_second: seen.every_second,
        alone: ran.alone,
        cores_mean: cores(mean(parts, cpu)),
        cores_p95: cores(most_of_the_time(parts, cpu)),
        cores_peak: cores(parts.iter().filter_map(cpu).max()),
        cpu_full_seconds: parts.iter().any(|part| part.cpu.is_some()).then(|| {
            let full = parts
                .iter()
                .filter(|part| part.cpu.is_some_and(|cpu| cpu > FULL));
            full.map(|part| part.millis).sum::<u64>() / 1000
        }),
        memory_peak_mib: parts
            .iter()
            .filter_map(|part| part.memory)
            .max()
            .map(|bytes| bytes.div_ceil(MIB)),
        gpus: seen.gpus,
        gpu_mean: small(mean(parts, gpu)),
        gpu_p95: small(most_of_the_time(parts, gpu)),
        gpu_memory_peak_mib: parts
            .iter()
            .filter_map(|part| Some(part.gpu?.1))
            .max()
            .map(|bytes| bytes.div_ceil(MIB)),
        net_in: total(parts, |part| part.received),
        net_out: total(parts, |part| part.sent),
        disk_written: total(parts, |part| part.disk_written),
        machine: machine(seen),
        account: ran.on.account.clone(),
        region: ran.server.region.clone(),
        server_type: ran.server.server_type.clone(),
        capacity: ran.server.capacity,
        price_per_hour: ran.server.price_per_hour,
        cost: ran.server.price_per_hour.per_hour_for(time),
    }
}

/// What the server itself showed. It does not say which GPU it has or for whom it was built.
fn machine(seen: &Seen) -> Specs {
    let gpus = seen.gpus.map(|count| match count {
        0 => Gpus::NONE,
        count => Gpus {
            count,
            model: None,
            memory_mib: seen.gpu_memory.map(|all| all / u64::from(count) / MIB),
        },
    });
    Specs {
        cpus: seen.cores,
        memory_mib: seen.memory.map(|bytes| bytes / MIB),
        gpus,
        arch: None,
    }
}

fn mean(parts: &[Part], of: impl Fn(&Part) -> Option<u64>) -> Option<u64> {
    let known = || {
        parts
            .iter()
            .filter_map(|part| of(part).zip(Some(part.millis)))
    };
    let all: u128 = known().map(|(_, millis)| u128::from(millis)).sum();
    let sum: u128 = known()
        .map(|(value, millis)| u128::from(value) * u128::from(millis))
        .sum();
    u64::try_from(sum.checked_div(all)?).ok()
}

/// The value that was not passed for 95 percent of the time that was seen.
fn most_of_the_time(parts: &[Part], of: impl Fn(&Part) -> Option<u64>) -> Option<u64> {
    let known = parts
        .iter()
        .filter_map(|part| of(part).zip(Some(part.millis)));
    let mut known: Vec<(u64, u64)> = known.collect();
    known.sort_unstable();
    let all: u128 = known.iter().map(|(_, millis)| u128::from(*millis)).sum();
    let mut until = 0_u128;
    for (value, millis) in known {
        until += u128::from(millis);
        if until * 100 >= all * 95 {
            return Some(value);
        }
    }
    None
}

/// Bytes, out of bytes in a second. It is the least that it can be when a part of the time was not seen.
fn total(parts: &[Part], of: impl Fn(&Part) -> Option<u64>) -> Option<u64> {
    let mut known = parts
        .iter()
        .filter_map(|part| of(part).zip(Some(part.millis)))
        .peekable();
    known.peek()?;
    let all: u128 = known
        .map(|(rate, millis)| u128::from(rate) * u128::from(millis))
        .sum();
    u64::try_from(all / 1000).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_peak_is_no_need_and_a_time_that_nobody_saw_is_no_zero() {
        let part = |cpu, millis| Part {
            millis,
            cpu,
            ..Part::default()
        };
        let parts = [
            part(Some(200), 96_000),
            part(Some(1000), 4000),
            part(None, 9000),
        ];
        let cpu = |part: &Part| part.cpu.map(u64::from);
        assert_eq!(most_of_the_time(&parts, cpu), Some(200));
        assert_eq!(mean(&parts, cpu), Some(232));
        assert_eq!(mean(&parts, |part| part.memory), None);
        assert_eq!(total(&parts, |part| part.sent), None);
    }
}
