//! What a server did between two looks at it.

use anyrig_types::look::{GpuLook, Look, Net, per_second};
use jiff::{SignedDuration, Timestamp};

/// Two looks that are further apart than this say nothing about the time between. The mean of the counters would
/// still be true, but an hour of full work disappears in the mean of a day. A command takes a look too, so two
/// of them an hour apart have to be enough.
pub const FAR: SignedDuration = SignedDuration::from_mins(70);
/// For a GPU it is this, because its driver keeps no counter and nobody knows what it did meanwhile.
/// The background service looks every five minutes, so it is a little more than that.
pub const FAR_FOR_GPU: SignedDuration = SignedDuration::from_mins(7);
/// Two looks that are nearer than this say nothing about it either. What a look itself costs the server would
/// count as its work, and a server that does nothing would look busy.
pub const NEAR: SignedDuration = SignedDuration::from_secs(5);
/// The moment of a server's start is the difference of two clocks, and the look itself takes a while. Moments
/// that differ by more are two starts.
const ONE_START: SignedDuration = SignedDuration::from_mins(1);

/// The time between two looks or of one sample, and what is known of it. A share is in thousandths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stretch {
    pub from: Timestamp,
    pub to: Timestamp,
    /// The mean of all cores.
    pub cpu: Option<u32>,
    /// Bytes, the most that was seen.
    pub memory: Option<u64>,
    /// Bytes in a second, as the next two. The looks do not read it.
    pub disk_written: Option<u64>,
    pub received: Option<u64>,
    pub sent: Option<u64>,
    pub gpu: Gpu,
}

/// What is known of the GPUs in that time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gpu {
    /// The server has none.
    None,
    /// The busier one of the two looks, and bytes of memory.
    Seen { busy: u32, memory: u64 },
    /// It has some, and the two looks are too far apart.
    TooFar,
    /// It has some or may have some, and nobody could read them.
    Unread,
}

/// Why there is no value over a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    /// Nobody looked for too long.
    NobodyLooked,
    /// The server started anew at this moment.
    Reboot(Timestamp),
    /// The server did not say since when it runs, so nobody can tell whether it started anew.
    NotKnown,
}

/// The mean of the time between the two, or why there is none. After a reboot every counter begins again, and
/// a difference over it would be a huge number or a small one that looks right.
pub fn between(a: &Look, b: &Look) -> Result<Stretch, Gap> {
    let time = b.at.duration_since(a.at);
    let (Some(first), Some(second)) = (a.booted(), b.booted()) else {
        return Err(Gap::NotKnown);
    };
    if b.up < a.up || second.duration_since(first).abs() > ONE_START {
        return Err(Gap::Reboot(second.max(a.at)));
    }
    if time <= SignedDuration::ZERO || time > FAR {
        return Err(Gap::NobodyLooked);
    }
    let rate = |of: fn(&Net) -> u64| {
        let (a, b) = a.net.as_ref().zip(b.net.as_ref())?;
        per_second(of(a), of(b), time.as_millis().unsigned_abs())
    };
    Ok(Stretch {
        from: a.at,
        to: b.at,
        cpu: a.cpu.zip(b.cpu).and_then(|(a, b)| b.since(&a)),
        disk_written: None,
        memory: a.memory.zip(b.memory).map(|(a, b)| a.used.max(b.used)),
        received: rate(|net| net.received),
        sent: rate(|net| net.sent),
        gpu: gpu(a, b, time),
    })
}

fn gpu(a: &Look, b: &Look, time: SignedDuration) -> Gpu {
    match a.gpus.zip(b.gpus) {
        None => Gpu::Unread,
        Some((a, b)) if a.count == 0 && b.count == 0 => Gpu::None,
        Some(_) if time > FAR_FOR_GPU => Gpu::TooFar,
        Some((a, b)) => Gpu::Seen {
            busy: a.busy.max(b.busy),
            memory: a.memory.used.max(b.memory.used),
        },
    }
}

impl Stretch {
    /// Bytes in a second, both ways together.
    pub fn net(&self) -> Option<u64> {
        self.received?.checked_add(self.sent?)
    }

    pub fn time(&self) -> SignedDuration {
        self.to.duration_since(self.from)
    }

    /// This value of it with the time that it stands for, for a mean.
    pub(crate) fn weighted(&self, of: impl Fn(&Self) -> Option<u64>) -> Option<(u64, u64)> {
        Some((of(self)?, u64::try_from(self.millis()).ok()?))
    }

    /// Thousandths of a second.
    pub fn millis(&self) -> u128 {
        u128::try_from(self.time().as_millis()).unwrap_or_default()
    }
}

/// The time between each two looks, first to last. A look sooner than [`NEAR`] after another begins and ends
/// none. Nothing is lost by that: the counters of the next look hold what it saw, and its GPUs count with the
/// look before it.
pub fn stretches(looks: &[Look]) -> impl DoubleEndedIterator<Item = (Look, Look)> {
    let mut apart: Vec<Look> = Vec::with_capacity(looks.len());
    for look in looks {
        match apart.last_mut() {
            Some(last) if look.at.duration_since(last.at) < NEAR => {
                last.gpus = busier(last.gpus, look.gpus);
            }
            _ => apart.push(*look),
        }
    }
    (1..apart.len()).map(move |at| (apart[at - 1], apart[at]))
}

fn busier(a: Option<GpuLook>, b: Option<GpuLook>) -> Option<GpuLook> {
    match (a, b) {
        (Some(a), Some(b)) if b.busy > a.busy => Some(b),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use anyrig_types::look::{Cpu, Filled, Net};

    use super::*;

    /// A look this many minutes after the server's start, which has worked for `busy` of its `minute * 6000`
    /// hundredths and sent this many bytes.
    pub(crate) fn look(minute: i64, busy: u64, sent: u64) -> Look {
        let up = u64::try_from(minute * 6000).expect("no minus");
        Look {
            up: Some(up),
            cpu: Some(Cpu { busy, all: up }),
            cores: Some(1),
            memory: Some(Filled {
                used: 100,
                total: 1000,
            }),
            net: Some(Net { received: 0, sent }),
            gpus: Some(GpuLook::NONE),
            ..Look::at(at(minute))
        }
    }

    pub(crate) fn at(minute: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + minute * 60).expect("a time")
    }

    #[test]
    fn a_look_right_after_another_is_no_time_of_its_own() {
        let gpu = GpuLook {
            count: 1,
            busy: 900,
            memory: Filled { used: 1, total: 2 },
        };
        let soon = Look {
            at: at(20) + SignedDuration::from_secs(1),
            gpus: Some(gpu),
            ..look(20, 100, 50_000)
        };
        let looks = [look(10, 0, 0), look(20, 0, 0), soon, look(30, 0, 0)];
        let all: Vec<_> = stretches(&looks).collect();
        let times: Vec<_> = all.iter().map(|(a, b)| (a.at, b.at)).collect();
        assert_eq!(times, [(at(10), at(20)), (at(20), at(30))]);
        // What it saw of the GPU is not lost.
        assert_eq!(all[0].1.gpus, Some(gpu));
        assert_eq!(stretches(&looks[..1]).count(), 0);
    }

    #[test]
    fn two_looks_give_the_mean_and_a_reboot_gives_nothing() {
        let stretch = between(&look(10, 0, 0), &look(20, 6000, 600_000)).expect("a value");
        assert_eq!((stretch.cpu, stretch.net()), (Some(100), Some(1000)));
        // It started anew five minutes ago, and its counters are small again.
        let anew = Look {
            at: at(30),
            ..look(5, 100, 100)
        };
        assert_eq!(between(&look(20, 6000, 0), &anew), Err(Gap::Reboot(at(25))));
        // The same after so long a time that they are larger than before.
        let late = Look {
            at: at(60),
            ..look(30, 9000, 9000)
        };
        assert_eq!(between(&look(20, 10, 10), &late), Err(Gap::Reboot(at(30))));
        assert_eq!(
            between(&look(10, 0, 0), &look(200, 0, 0)),
            Err(Gap::NobodyLooked)
        );
    }
}
