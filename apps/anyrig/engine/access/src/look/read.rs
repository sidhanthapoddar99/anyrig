//! From the lines of the script to a look. What a server prints is hostile until it is checked here.

use anyrig_types::look::{Cpu, Filled, GpuLook, Look, Net};
use jiff::Timestamp;

/// A whole answer is far shorter than this.
pub(super) const MOST: usize = 64 * 1024;
const LINE: usize = 4 * 1024;
const GPUS: usize = 64;
const KIB: u64 = 1024;
const MICROS_PER_CENTI: u64 = 10_000;

/// What stands in the lines, before it is put together.
#[derive(Default)]
struct Lines {
    up: Option<u64>,
    cpu: Option<Cpu>,
    cores: Option<u32>,
    memory: Option<Filled>,
    disk: Option<Filled>,
    net: Option<Net>,
    share: Option<Share>,
    gpus: Vec<OneGpu>,
    gpu_word: Option<GpuWord>,
}

/// What a container may use of its host.
enum Share {
    /// It is one, and nothing says what it may use. Then the host's numbers are not its own.
    Unread,
    Read {
        /// Millionths of a second that its processes worked.
        busy: u64,
        /// Thousandths of a core. Nothing without a limit.
        limit: Option<u64>,
        cores: Option<u32>,
        used: u64,
        most: Option<u64>,
    },
}

struct OneGpu {
    /// Hundredths.
    busy: u32,
    used: u64,
    total: u64,
}

#[derive(PartialEq, Eq)]
enum GpuWord {
    None,
    Unread,
    Asked,
}

/// Reads all of it, or says which part is not what the script writes. A part that is missing is nothing in the
/// look, and a part that is wrong is an error, because nobody could say what else is wrong then.
pub(super) fn look(said: &[u8], at: Timestamp) -> Result<Look, String> {
    if said.len() > MOST {
        return Err("it is too long".to_owned());
    }
    let text = std::str::from_utf8(said).map_err(|_| "it is no text".to_owned())?;
    let mut lines = text.lines();
    if lines.next() != Some("look 1") {
        return Err("it does not begin as it should".to_owned());
    }
    let mut all = Lines::default();
    let mut has_ended = false;
    for line in lines {
        if line.len() > LINE {
            return Err("a line is too long".to_owned());
        }
        if has_ended {
            return Err("it goes on after its end".to_owned());
        }
        if line == "end" {
            has_ended = true;
            continue;
        }
        let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
        all.take(kind, rest)
            .ok_or_else(|| format!("its line about {} is wrong", name_of(kind)))?;
    }
    if !has_ended {
        return Err("it broke off".to_owned());
    }
    all.into_look(at)
}

/// The words of the server itself never go into a message.
fn name_of(kind: &str) -> &'static str {
    let known = [
        ("up", "the time since its start"),
        ("box", "its share of the host"),
        ("cpu", "the CPU"),
        ("cores", "the cores"),
        ("memory", "the memory"),
        ("disk", "the disk"),
        ("net", "the network"),
        ("gpu", "the GPU"),
    ];
    let known = known.into_iter().find(|(word, _)| *word == kind);
    known.map_or("something that nobody asked for", |(_, name)| name)
}

impl Lines {
    fn take(&mut self, kind: &str, rest: &str) -> Option<()> {
        match kind {
            "up" => self.up = Some(centis(rest)?),
            "cpu" => self.cpu = Some(cpu(rest)?),
            // A kernel that names no single core leaves it not known.
            "cores" => self.cores = Some(rest.parse().ok()?).filter(|cores| *cores > 0),
            "memory" => {
                let [total, free] = kib(rest)?;
                self.memory = Some(Filled {
                    used: total.saturating_sub(free),
                    total,
                });
            }
            "disk" => {
                let [total, used] = kib(rest)?;
                self.disk = Some(Filled { used, total });
            }
            "net" => {
                let [received, sent] = numbers(rest)?;
                self.net = Some(Net { received, sent });
            }
            "box" => self.share = Some(share(rest)?),
            "gpu" => match rest {
                "none" => self.gpu_word = Some(GpuWord::None),
                "unread" => self.gpu_word = Some(GpuWord::Unread),
                "asked" => self.gpu_word = Some(GpuWord::Asked),
                one => self.add_gpu(one)?,
            },
            _ => return None,
        }
        Some(())
    }

    /// A card that does not say how busy it is, as some do, makes all of them not known.
    fn add_gpu(&mut self, rest: &str) -> Option<()> {
        if self.gpus.len() == GPUS {
            return None;
        }
        let words: Vec<_> = rest.split(',').map(str::trim).collect();
        let [_, busy, used, total] = words.as_slice() else {
            // The program printed a sentence, such as that it cannot talk to its driver.
            self.gpu_word = Some(GpuWord::Unread);
            return Some(());
        };
        let mib = |word: &str| {
            word.parse::<u32>()
                .ok()
                .map(|mib| u64::from(mib) * KIB * KIB)
        };
        let read = busy.parse::<u32>().ok().zip(mib(used).zip(mib(total)));
        match read {
            Some((busy, (used, total))) if busy <= 100 => {
                self.gpus.push(OneGpu { busy, used, total });
            }
            Some(_) => return None,
            None => self.gpu_word = Some(GpuWord::Unread),
        }
        Some(())
    }

    fn into_look(self, at: Timestamp) -> Result<Look, String> {
        let gpus = self.gpus()?;
        let mut look = Look {
            up: self.up,
            cpu: self.cpu,
            cores: self.cores,
            memory: self.memory,
            disk: self.disk,
            net: self.net,
            gpus,
            ..Look::at(at)
        };
        match self.share {
            None => {}
            // A host with 64 busy cores says nothing about a container on it.
            Some(Share::Unread) => {
                (look.cpu, look.cores, look.memory) = (None, None, None);
            }
            Some(Share::Read {
                busy,
                limit,
                cores,
                used,
                most,
            }) => {
                // Without a limit it may use every core that it sees.
                let cores = cores.or(self.cores);
                let limit = limit.or_else(|| Some(u64::from(cores?) * 1000));
                look.cores = limit.and_then(|limit| u32::try_from(limit.div_ceil(1000)).ok());
                // Both in millionths of a second of one core.
                look.cpu = self.up.zip(limit).and_then(|(up, limit)| {
                    let all = u128::from(up) * u128::from(MICROS_PER_CENTI) * u128::from(limit);
                    let all = u64::try_from(all / 1000).ok()?;
                    Some(Cpu { busy, all })
                });
                let total = most.or(self.memory.map(|its| its.total));
                look.memory = total.map(|total| Filled { used, total });
            }
        }
        Ok(look)
    }

    fn gpus(&self) -> Result<Option<GpuLook>, String> {
        match self.gpu_word {
            Some(GpuWord::None) if self.gpus.is_empty() => Ok(Some(GpuLook::NONE)),
            // Asked, and it named none: its driver may be broken, so nobody can tell.
            Some(GpuWord::Asked) if !self.gpus.is_empty() => {
                let count = u32::try_from(self.gpus.len()).map_err(|e| e.to_string())?;
                let sum = |of: fn(&OneGpu) -> u64| self.gpus.iter().map(of).sum::<u64>();
                let busy = self.gpus.iter().map(|gpu| gpu.busy).sum::<u32>();
                Ok(Some(GpuLook {
                    count,
                    busy: busy * 10 / count,
                    memory: Filled {
                        used: sum(|gpu| gpu.used),
                        total: sum(|gpu| gpu.total),
                    },
                }))
            }
            _ => Ok(None),
        }
    }
}

/// Such as `12345.67`, in hundredths.
fn centis(text: &str) -> Option<u64> {
    let (seconds, parts) = text.split_once('.')?;
    let parts: u8 = parts.parse().ok().filter(|_| parts.len() == 2)?;
    let seconds = u64::from(seconds.parse::<u32>().ok()?);
    Some(seconds * 100 + u64::from(parts))
}

/// The first eight counts of the kernel. What it adds behind them is part of those already. Waiting for a disk
/// is no work, and what the machine below gave to somebody else was none of this server.
fn cpu(text: &str) -> Option<Cpu> {
    let counts: Option<Vec<u64>> = text
        .split_whitespace()
        .take(8)
        .map(|word| word.parse().ok())
        .collect();
    let [user, nice, system, idle, waits, irq, soft, stolen] = counts?.try_into().ok()?;
    let sum = |counts: &[u64]| {
        counts
            .iter()
            .try_fold(0_u64, |sum, count| sum.checked_add(*count))
    };
    let busy = sum(&[user, nice, system, irq, soft])?;
    let all = sum(&[busy, idle, waits, stolen])?;
    Some(Cpu { busy, all })
}

fn share(text: &str) -> Option<Share> {
    if text == "unread" {
        return Some(Share::Unread);
    }
    let words: Vec<_> = text.split(' ').collect();
    let [busy, quota, period, cores, used, most, cached] = words.as_slice() else {
        return None;
    };
    let number = |word: &str| word.parse::<u64>().ok();
    let or_none = |word: &str| match word {
        "max" => Some(None),
        word => number(word).map(Some),
    };
    let period = number(period).filter(|period| *period > 0)?;
    let limit = match or_none(quota)? {
        Some(quota) => Some(quota.checked_mul(1000)? / period).filter(|limit| *limit > 0),
        None => None,
    };
    Some(Share::Read {
        busy: number(busy)?,
        limit,
        cores: cores.parse().ok().filter(|cores| *cores > 0),
        // Files that were only read can go at any moment, so they are not in use.
        used: number(used)?.saturating_sub(number(cached)?),
        most: or_none(most)?,
    })
}

fn numbers<const N: usize>(text: &str) -> Option<[u64; N]> {
    let numbers: Option<Vec<u64>> = text.split(' ').map(|word| word.parse().ok()).collect();
    numbers?.try_into().ok()
}

fn kib(text: &str) -> Option<[u64; 2]> {
    let [one, two] = numbers(text)?;
    Some([one.checked_mul(KIB)?, two.checked_mul(KIB)?])
}

#[cfg(test)]
mod tests;
