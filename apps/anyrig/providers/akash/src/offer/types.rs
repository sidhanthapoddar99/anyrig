//! The types of server that anyrig offers on Akash.
//!
//! The network has none of its own: a person describes a machine, and providers bid for it. Every other part of
//! anyrig works with named types that have a price, so this is a short list of fixed sizes. A name says
//! everything, and is read back here alone.

use anyrig_types::specs::{Gpus, Specs};
use serde::{Deserialize, Serialize};

pub(crate) const GIB: u64 = 1 << 30;
/// The numbers of GPUs, and the CPUs of the types without one, that are offered.
pub(crate) const COUNTS: [u32; 4] = [1, 2, 4, 8];
pub(crate) const CPUS: [u32; 4] = [2, 4, 8, 16];
/// The type for somebody who named none.
pub(crate) const USUAL: &str = "cpu.2";

/// What one container gets. It is also what the network is asked a price for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Size {
    pub(crate) cpus: u32,
    pub(crate) memory_gib: u32,
    pub(crate) disk_gib: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Gpu {
    /// As the network writes it, such as `rtx4090`.
    pub(crate) model: String,
    pub(crate) memory_gib: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rig {
    /// How many, and which.
    pub(crate) gpus: Option<(u32, Gpu)>,
    pub(crate) size: Size,
}

impl Rig {
    pub(crate) fn cpu(cpus: u32) -> Self {
        Self {
            gpus: None,
            size: Size {
                cpus,
                memory_gib: 4 * cpus,
                disk_gib: 50,
            },
        }
    }

    /// The CPUs, memory and disk grow with the GPUs, by what Akash's own pages advise for one.
    pub(crate) fn gpu(count: u32, gpu: Gpu) -> Self {
        let (cpus, memory_gib, disk_gib) = match gpu.memory_gib {
            0..=16 => (4, 16, 50),
            17..=32 => (8, 32, 100),
            33..=80 => (12, 64, 200),
            _ => (16, 96, 200),
        };
        Self {
            gpus: Some((count, gpu)),
            size: Size {
                cpus: cpus * count,
                memory_gib: memory_gib * count,
                disk_gib: disk_gib * count,
            },
        }
    }

    /// Reads `cpu.4` or `rtx4090-24g.1`. `None` for every other text.
    pub(crate) fn read(name: &str) -> Option<Self> {
        let (kind, count) = name.split_once('.')?;
        let count: u32 = count.parse().ok()?;
        let rig = if kind == "cpu" {
            CPUS.contains(&count).then(|| Self::cpu(count))?
        } else {
            let (model, memory) = kind.rsplit_once('-')?;
            let gpu = Gpu {
                model: is_model(model).then(|| model.to_owned())?,
                memory_gib: memory.strip_suffix('g')?.parse().ok()?,
            };
            (COUNTS.contains(&count) && gpu.memory_gib > 0).then(|| Self::gpu(count, gpu))?
        };
        // One type has one name, so `cpu.02` is none.
        (rig.name() == name).then_some(rig)
    }

    pub(crate) fn name(&self) -> String {
        match &self.gpus {
            Some((count, gpu)) => format!("{}-{}g.{count}", gpu.model, gpu.memory_gib),
            None => format!("cpu.{}", self.size.cpus),
        }
    }

    /// The architecture is left out, because no bid and no list says it.
    pub(crate) fn specs(&self) -> Specs {
        let gpus = match &self.gpus {
            Some((count, gpu)) => Gpus {
                count: *count,
                model: Some(gpu.model.to_uppercase()),
                memory_mib: Some(u64::from(gpu.memory_gib) * 1024),
            },
            None => Gpus::NONE,
        };
        Specs {
            cpus: Some(self.size.cpus),
            memory_mib: Some(u64::from(self.size.memory_gib) * 1024),
            gpus: Some(gpus),
            arch: None,
        }
    }
}

/// A model as the network writes it. It goes into the document and into an attribute's name.
pub(crate) fn is_model(text: &str) -> bool {
    let is_plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    !text.is_empty() && text.len() <= 40 && text.bytes().all(is_plain) && !text.starts_with('-')
}

/// Reads `24Gi`. Any other measure is not read, because a guess would name another card.
pub(crate) fn gib(text: &str) -> Option<u32> {
    let number = text.strip_suffix("Gi")?.parse().ok()?;
    (number > 0).then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_says_the_whole_type() {
        for (name, cpus, memory, disk) in [
            ("cpu.2", 2, 8, 50),
            ("rtx4090-24g.1", 8, 32, 100),
            ("a100-80g.4", 48, 256, 800),
            ("pro6000se-96g.1", 16, 96, 200),
        ] {
            let rig = Rig::read(name).expect(name);
            let size = rig.size;
            assert_eq!(
                (size.cpus, size.memory_gib, size.disk_gib),
                (cpus, memory, disk)
            );
            assert_eq!(rig.name(), name);
        }
        for wrong in [
            "",
            "cpu",
            "cpu.3",
            "cpu.02",
            "cpu.2.1",
            "rtx4090.1",
            "rtx4090-24.1",
            "rtx4090-24g.3",
            "RTX4090-24g.1",
            "a/b-24g.1",
            "-24g.1",
            "x-0g.1",
        ] {
            assert_eq!(Rig::read(wrong), None, "{wrong:?}");
        }
    }
}
