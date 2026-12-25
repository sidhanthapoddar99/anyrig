//! Invented looks at the servers that run: a busy one with a time that nobody saw, one whose GPU does nothing
//! any more, and one with two GPUs.

use anyrig_store::Change;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    look::{Cpu, Filled, GpuLook, Look, Net},
};
use jiff::{SignedDuration, Timestamp};

const GIB: u64 = 1 << 30;

/// One machine, and what it does while it works. Shares are thousandths, and memory is GiB.
struct Shape {
    cores: u32,
    memory: u64,
    gpus: u32,
    gpu_memory: u64,
    cpu: u64,
    gpu: u32,
}

const SHAPES: [(usize, Shape); 3] = [
    (
        0,
        Shape {
            cores: 32,
            memory: 64,
            gpus: 0,
            gpu_memory: 0,
            cpu: 870,
            gpu: 0,
        },
    ),
    (
        3,
        Shape {
            cores: 44,
            memory: 176,
            gpus: 2,
            gpu_memory: 48,
            cpu: 210,
            gpu: 930,
        },
    ),
    (
        5,
        Shape {
            cores: 16,
            memory: 64,
            gpus: 1,
            gpu_memory: 24,
            cpu: 140,
            gpu: 960,
        },
    ),
];

/// Nobody saw these minutes of the first machine, as when this computer sleeps.
const SLEPT: std::ops::Range<i64> = -62..-41;

/// A look for each minute since the start, up to now. The machine works until `until`, in minutes from now.
pub(super) fn add(
    write: &Change<'_>,
    (server, machine): (&RecordId, usize),
    (now, started, until): (Timestamp, i64, i64),
) -> Result<(), Refusal> {
    let Some((_, shape)) = SHAPES.iter().find(|(its, _)| *its == machine) else {
        return Ok(());
    };
    let (mut busy, mut all, mut received) = (0, 0, 0);
    for minute in started + 1..=0 {
        let works = minute < until;
        // A wave, so that the lines on a page are not flat.
        let wave = minute.rem_euclid(23).unsigned_abs() * 4;
        let share = if works { shape.cpu + wave } else { 6 };
        let ticks = u64::from(shape.cores) * 6_000;
        all += ticks;
        busy += ticks * share.min(1_000) / 1_000;
        received += if works { 90_000_000 } else { 40_000 };
        if machine == 0 && SLEPT.contains(&minute) {
            continue;
        }
        let filled = |total: u64, thousandths: u64| Filled {
            used: total * GIB / 1_000 * thousandths,
            total: total * GIB,
        };
        let look = Look {
            up: Some((minute - started).unsigned_abs() * 6_000),
            cpu: Some(Cpu { busy, all }),
            cores: Some(shape.cores),
            memory: Some(filled(shape.memory, if works { 410 + wave } else { 60 })),
            disk: Some(filled(200, 370)),
            net: Some(Net {
                received,
                sent: received / 9,
            }),
            gpus: Some(GpuLook {
                count: shape.gpus,
                busy: if works { shape.gpu } else { 0 },
                memory: filled(shape.gpu_memory, if works { 780 } else { 0 }),
            }),
            ..Look::at(now + SignedDuration::from_mins(minute))
        };
        write.add_look(server, &look)?;
    }
    Ok(())
}
