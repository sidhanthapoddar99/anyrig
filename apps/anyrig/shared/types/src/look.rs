//! One look at a server: what its kernel had counted at that moment, and what was in use.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

/// What was read at one moment. Nothing where the server did not say it, and never a zero in its place.
///
/// The counters are kept as they were read, because two of them give the true mean of the time between, also
/// when this computer slept meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// By the clock of this computer.
    pub at: Timestamp,
    /// Hundredths of a second since the server started. Two looks that differ in the moment of the start have a
    /// reboot between them.
    pub up: Option<u64>,
    pub cpu: Option<Cpu>,
    /// The cores that it may use. In a container that is its share of the host, rounded up.
    pub cores: Option<u32>,
    /// Bytes.
    pub memory: Option<Filled>,
    /// Bytes, of the disk that holds `/`.
    pub disk: Option<Filled>,
    pub net: Option<Net>,
    /// Nothing when it has some and nobody can tell what they do. Without one the count is 0.
    pub gpus: Option<GpuLook>,
}

/// Time that was worked and time that could have been, in a unit of the server's own. Only the share counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cpu {
    pub busy: u64,
    pub all: u64,
}

impl Cpu {
    /// The share of its time that was worked since `before`, in thousandths. Nothing when no time could have been
    /// worked, and nothing when the count began again. The samples of a run and the looks at a server both go by
    /// this one.
    pub fn since(&self, before: &Self) -> Option<u32> {
        let all = self.all.checked_sub(before.all).filter(|all| *all > 0)?;
        let busy = self.busy.checked_sub(before.busy)?;
        let share = u128::from(busy) * 1000 / u128::from(all);
        // The two are not read in the same instant, so a server at full work can come out a little higher.
        u32::try_from(share.min(1000)).ok()
    }
}

/// What was counted in a second, out of two counts that lie this many thousandths of a second apart. Nothing when
/// the count began again, as for a device that went away and took its count with it.
pub fn per_second(before: u64, now: u64, millis: u128) -> Option<u64> {
    let more = u128::from(now.checked_sub(before)?);
    u64::try_from((more * 1000).checked_div(millis)?).ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filled {
    pub used: u64,
    pub total: u64,
}

/// Bytes since the server started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Net {
    pub received: u64,
    pub sent: u64,
}

/// All GPUs together, at one moment. Their driver keeps no counter, so nothing is known between two moments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuLook {
    pub count: u32,
    /// Thousandths of what all of them can do.
    pub busy: u32,
    /// Bytes.
    pub memory: Filled,
}

impl GpuLook {
    pub const NONE: Self = Self {
        count: 0,
        busy: 0,
        memory: Filled { used: 0, total: 0 },
    };
}

impl Look {
    /// One that saw nothing yet.
    pub const fn at(at: Timestamp) -> Self {
        Self {
            at,
            up: None,
            cpu: None,
            cores: None,
            memory: None,
            disk: None,
            net: None,
            gpus: None,
        }
    }

    /// When the server started, by the clock of this computer.
    pub fn booted(&self) -> Option<Timestamp> {
        let up = i64::try_from(self.up?).ok()?.checked_mul(10)?;
        self.at.checked_sub(SignedDuration::from_millis(up)).ok()
    }
}

/// A server that gave no answer the last time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Silence {
    /// The first look without an answer.
    pub since: Timestamp,
    /// The last one.
    pub last: Timestamp,
    /// How many in a row.
    pub times: u32,
    /// What went wrong, in words.
    pub why: String,
}

/// What a server did in one hour. The means are over the time that was seen, and nothing stands for the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HourUse {
    /// Its beginning, a whole hour in UTC.
    pub hour: Timestamp,
    pub seconds_seen: u32,
    /// The part of them that belongs to a time in which it did nothing for long enough to be called idle.
    pub idle_seconds: u32,
    /// Thousandths of what all cores can do.
    pub cpu: Option<Level>,
    /// Bytes.
    pub memory: Option<Level>,
    /// For how many seconds the GPUs were seen, and thousandths of what all of them can do.
    pub gpu_seconds: u32,
    pub gpu: Option<Level>,
    /// Bytes in a second, both ways together.
    pub net: Option<Level>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub mean: u64,
    /// The highest mean of the time between two looks.
    pub most: u64,
}
