//! What was seen of a server while a command ran on it.
//!
//! [`Seconds`] is the one place where that comes from. The looks give a part of it: true means, and only the
//! peaks that somebody happened to see. Whoever keeps a sample for every second of a run fills in the same
//! shape, sets `every_second`, and nothing else here changes.

use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    record::{Body, Record},
};
use jiff::{SignedDuration, Timestamp};

use crate::between::{FAR, Gpu, between, stretches};

/// All that was seen of one run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// Whether every second has a part of its own. Without that no peak is certain.
    pub every_second: bool,
    pub cores: Option<u32>,
    /// Bytes.
    pub memory: Option<u64>,
    /// 0 for none.
    pub gpus: Option<u32>,
    /// Bytes, of all of them together.
    pub gpu_memory: Option<u64>,
    /// First to last. A time that nobody saw is in none of them.
    pub parts: Vec<Part>,
}

/// A time that was seen. Shares are thousandths, and all others are bytes or bytes in a second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Part {
    pub millis: u64,
    pub cpu: Option<u32>,
    pub memory: Option<u64>,
    pub disk_written: Option<u64>,
    pub received: Option<u64>,
    pub sent: Option<u64>,
    /// How busy all GPUs were, and the memory in use on them.
    pub gpu: Option<(u32, u64)>,
}

pub trait Seconds {
    /// Nothing when nobody saw anything of this run.
    fn seen(&self, run: &Record) -> Result<Option<Seen>, Refusal>;
}

impl Seconds for Store {
    fn seen(&self, run: &Record) -> Result<Option<Seen>, Refusal> {
        let Body::Run(its) = &run.body else {
            return Ok(None);
        };
        let Some(ended) = its.ended_at else {
            return Ok(None);
        };
        let from = run.created_at.checked_sub(FAR).unwrap_or(Timestamp::MIN);
        let looks = self.looks(&its.server, from)?;
        let mut seen = Seen::default();
        for (a, b) in stretches(&looks) {
            let Ok(stretch) = between(&a, &b) else {
                continue;
            };
            let inside = stretch
                .to
                .min(ended)
                .duration_since(stretch.from.max(run.created_at));
            if !belongs(inside, stretch.time()) {
                continue;
            }
            seen.cores = b.cores.or(seen.cores);
            seen.memory = b.memory.map(|its| its.total).or(seen.memory);
            if let Some(gpus) = b.gpus {
                seen.gpus = Some(gpus.count);
                seen.gpu_memory = Some(gpus.memory.total);
            }
            seen.parts.push(Part {
                millis: u64::try_from(inside.as_millis()).unwrap_or_default(),
                cpu: stretch.cpu,
                memory: stretch.memory,
                // The looks do not read it.
                disk_written: None,
                received: stretch.received,
                sent: stretch.sent,
                gpu: match stretch.gpu {
                    Gpu::Seen { busy, memory } => Some((busy, memory)),
                    Gpu::None | Gpu::TooFar | Gpu::Unread => None,
                },
            });
        }
        Ok((!seen.parts.is_empty()).then_some(seen))
    }
}

/// Whether a time between two looks says something of the run: nine tenths of it have to lie inside. The rest
/// would mix in what the server did before or behind it.
fn belongs(inside: SignedDuration, all: SignedDuration) -> bool {
    inside > SignedDuration::ZERO && inside.as_millis() * 10 >= all.as_millis() * 9
}
