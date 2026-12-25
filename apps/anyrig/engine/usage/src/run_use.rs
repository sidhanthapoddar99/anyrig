//! What one run used, summed up out of everything that was seen of it.

use anyrig_types::{
    money::Usd,
    record::{Record, Run},
    sample::mean,
    specs::{Gpus, Specs},
    used::RunUse,
};
use jiff::Timestamp;

use crate::{
    between::{Gpu, Stretch},
    seen::Seen,
};

const MIB: u64 = 1024 * 1024;
/// Thousandths of all cores from which on the CPU counts as full. The last few go to the system itself.
pub const FULL: u32 = 950;

/// The run, the server that it ran on, and what stands around it.
pub struct Ran<'a> {
    pub record: &'a Record,
    pub run: &'a Run,
    pub ended_at: Timestamp,
    /// The server, rented or the person's own.
    pub on: &'a Record,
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
    let seen_seconds = parts
        .iter()
        .map(Stretch::millis)
        .sum::<u128>()
        .div_ceil(1000);
    // Thousandths of a core out of thousandths of all of them.
    let cores = |share: Option<u64>| Some(share? * u64::from(seen.cores?));
    let cpu = |part: &Stretch| part.cpu.map(u64::from);
    let gpu = |part: &Stretch| gpu(part).map(|(busy, _)| u64::from(busy));
    let gpu_memory = parts.iter().filter_map(self::gpu);
    // An own server has nothing of this but the price that its person set.
    let server = ran.on.server();
    let price: Option<Usd> =
        server.map_or(ran.run.price_per_hour, |server| Some(server.price_per_hour));
    let small = |share: Option<u64>| share.and_then(|share| u32::try_from(share).ok());
    RunUse {
        run: ran.record.id.clone(),
        server: ran.on.id.clone(),
        project: ran.record.project.clone(),
        command: ran.run.command.clone(),
        started_at: ran.record.created_at,
        ended_at: ran.ended_at,
        seconds,
        seconds_seen: u64::try_from(seen_seconds).unwrap_or(seconds).min(seconds),
        every_second: seen.every_second,
        alone: ran.alone,
        cores_mean: cores(mean(parts.iter().filter_map(|part| part.weighted(cpu)))),
        cores_p95: cores(most_of_the_time(parts, cpu)),
        cores_peak: cores(parts.iter().filter_map(cpu).max()),
        cpu_full_seconds: parts.iter().any(|part| part.cpu.is_some()).then(|| {
            let full = parts
                .iter()
                .filter(|part| part.cpu.is_some_and(|cpu| cpu > FULL));
            let millis = full.map(Stretch::millis).sum::<u128>();
            u64::try_from(millis / 1000).unwrap_or(seconds)
        }),
        memory_peak_mib: parts
            .iter()
            .filter_map(|part| part.memory)
            .max()
            .map(|bytes| bytes.div_ceil(MIB)),
        gpus: seen.gpus,
        gpu_mean: small(mean(parts.iter().filter_map(|part| part.weighted(gpu)))),
        gpu_p95: small(most_of_the_time(parts, gpu)),
        gpu_memory_peak_mib: gpu_memory
            .map(|(_, memory)| memory)
            .max()
            .map(|bytes| bytes.div_ceil(MIB)),
        net_in: total(parts, |part| part.received),
        net_out: total(parts, |part| part.sent),
        disk_written: total(parts, |part| part.disk_written),
        machine: machine(seen),
        account: ran.on.account.clone(),
        region: server.map(|server| server.region.clone()),
        server_type: server.map(|server| server.server_type.clone()),
        capacity: server.map(|server| server.capacity),
        price_per_hour: price,
        own_price: server.and_then(|server| server.own_price.as_deref().cloned()),
        cost: price.and_then(|price| price.per_hour_for(time)),
    }
}

/// How busy the GPUs were, and the memory in use on them.
const fn gpu(part: &Stretch) -> Option<(u32, u64)> {
    match part.gpu {
        Gpu::Seen { busy, memory } => Some((busy, memory)),
        Gpu::None | Gpu::TooFar | Gpu::Unread => None,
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

/// The value that was not passed for 95 percent of the time that was seen.
fn most_of_the_time(parts: &[Stretch], of: impl Fn(&Stretch) -> Option<u64>) -> Option<u64> {
    let known = parts.iter().filter_map(|part| part.weighted(&of));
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
fn total(parts: &[Stretch], of: impl Fn(&Stretch) -> Option<u64>) -> Option<u64> {
    let known = parts.iter().filter_map(|part| part.weighted(&of));
    let mut known = known.peekable();
    known.peek()?;
    let all: u128 = known
        .map(|(rate, millis)| u128::from(rate) * u128::from(millis))
        .sum();
    u64::try_from(all / 1000).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::between::tests::{at, look};

    #[test]
    fn a_short_peak_is_no_need_and_a_time_that_nobody_saw_is_no_zero() {
        let whole = crate::between::between(&look(1, 0, 0), &look(2, 0, 0)).expect("known");
        let part = |cpu, begin, seconds| Stretch {
            from: at(1) + jiff::SignedDuration::from_secs(begin),
            to: at(1) + jiff::SignedDuration::from_secs(begin + seconds),
            cpu,
            memory: None,
            sent: None,
            ..whole
        };
        let parts = [
            part(Some(200), 0, 96),
            part(Some(1000), 96, 4),
            part(None, 100, 9),
        ];
        let cpu = |part: &Stretch| part.cpu.map(u64::from);
        assert_eq!(most_of_the_time(&parts, cpu), Some(200));
        assert_eq!(total(&parts, |part| part.sent), None);
        assert_eq!(total(&parts, cpu), Some(200 * 96 + 4000));
    }
}
