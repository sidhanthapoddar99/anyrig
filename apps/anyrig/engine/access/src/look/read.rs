//! From the lines of the script to a look. What a server prints is hostile until it is checked here.

use std::collections::BTreeMap;

use anyrig_types::look::{Filled, GpuLook, Look, Net};
use jiff::Timestamp;

use crate::counters::{Counts, Gpus, OneGpu, Size, Word, together};

/// A whole answer is far shorter than this.
pub(super) const MOST: usize = 64 * 1024;
const LINE: usize = 4 * 1024;
const KIB: u64 = 1024;
/// No disk has more bytes than this.
const MOST_DISK: u64 = 1 << 60;

/// What stands in the lines, before it is put together.
#[derive(Default)]
struct Lines {
    size: Option<Size>,
    counts: Option<Counts>,
    disk: Option<Filled>,
    each: BTreeMap<u8, OneGpu>,
    gpus: Option<Gpus>,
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
        all.take(line)
            .ok_or_else(|| format!("its line about {} is wrong", name_of(line)))?;
    }
    if !has_ended {
        return Err("it broke off".to_owned());
    }
    Ok(all.into_look(at))
}

/// The words of the server itself never go into a message.
fn name_of(line: &str) -> &'static str {
    let known = [
        ("h", "its size"),
        ("s", "what it has counted"),
        ("disk", "the disk"),
        ("g", "the GPU"),
    ];
    let kind = line.split(' ').next().unwrap_or_default();
    let known = known.into_iter().find(|(word, _)| *word == kind);
    known.map_or("something that nobody asked for", |(_, name)| name)
}

impl Lines {
    fn take(&mut self, line: &str) -> Option<()> {
        if let Some(rest) = line.strip_prefix("disk ") {
            self.disk = Some(disk(rest)?);
            return Some(());
        }
        match Word::of(line)? {
            Word::Size(size) => self.size = Some(size),
            Word::Counts(counts, false) => self.counts = Some(counts),
            // Only the samples of a run end with one.
            Word::Counts(_, true) => return None,
            Word::Gpu(index, one) => {
                self.each.insert(index, one);
            }
            // One card that does not say how busy it is makes all of them not known.
            Word::Gpus(Gpus::Asked) if self.gpus == Some(Gpus::Unread) => {}
            Word::Gpus(gpus) => self.gpus = Some(gpus),
        }
        Some(())
    }

    fn into_look(self, at: Timestamp) -> Look {
        let gpus = self.gpus();
        let (size, counts) = (self.size, self.counts);
        // A host with 64 busy cores says nothing about a container on it.
        let own = size.filter(|size| !size.is_of_the_host());
        let both = counts.as_ref().zip(own.as_ref());
        Look {
            up: counts.map(|counts| counts.at),
            cpu: both.and_then(|(counts, size)| counts.cpu(size)),
            cores: own.and_then(|size| size.cores()),
            memory: both.and_then(|(counts, size)| {
                Some(Filled {
                    used: counts.used(size)?,
                    total: size.memory(),
                })
            }),
            disk: self.disk,
            net: counts.and_then(|counts| {
                Some(Net {
                    received: counts.received?,
                    sent: counts.sent?,
                })
            }),
            gpus,
            ..Look::at(at)
        }
    }

    fn gpus(&self) -> Option<GpuLook> {
        match self.gpus? {
            Gpus::None if self.each.is_empty() => Some(GpuLook::NONE),
            Gpus::Asked => together(self.each.values()),
            Gpus::None | Gpus::Unread => None,
        }
    }
}

fn disk(text: &str) -> Option<Filled> {
    let (total, used) = text.split_once(' ')?;
    let bytes = |word: &str| {
        let bytes = word.parse::<u64>().ok()?.checked_mul(KIB)?;
        (bytes <= MOST_DISK).then_some(bytes)
    };
    Some(Filled {
        used: bytes(used)?,
        total: bytes(total)?,
    })
}

#[cfg(test)]
mod tests {
    use anyrig_types::look::Cpu;

    use super::*;

    const UBUNTU: &str = "look 1\nh 4 16000000 whole\n\
                          s 5400.25 1000 0 500 90000 200 0 50 10 12000000 8 16 5000 7000\n\
                          g none\ndisk 100000000 20000000\nend\n";

    fn read(text: &str) -> Result<Look, String> {
        look(text.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn a_plain_server_is_read_whole() {
        let look = read(UBUNTU).expect("read");
        assert_eq!((look.up, look.cores), (Some(540_025), Some(4)));
        let cpu = Cpu {
            busy: 1550,
            all: 91_760,
        };
        assert_eq!(look.cpu, Some(cpu));
        let filled = |its: Option<Filled>| its.map(|its| (its.used, its.total));
        assert_eq!(filled(look.memory), Some((4_096_000_000, 16_384_000_000)));
        assert_eq!(filled(look.disk), Some((20_480_000_000, 102_400_000_000)));
        assert_eq!(look.gpus, Some(GpuLook::NONE));
        let net = Net {
            received: 5000,
            sent: 7000,
        };
        assert_eq!(look.net, Some(net));
    }

    #[test]
    fn a_container_that_does_not_say_its_share_shows_nothing_of_the_host() {
        let look = read(&UBUNTU.replace("whole", "unread")).expect("read");
        assert_eq!((look.cpu, look.cores, look.memory), (None, None, None));
        assert!(look.up.is_some() && look.net.is_some());
        let own = UBUNTU
            .replace("whole", "200000 100000 4 8192")
            .replace("7000\n", "7000 5000000 3000 1000\n");
        let look = read(&own).expect("read");
        let memory = Filled {
            used: 2000,
            total: 8192,
        };
        assert_eq!((look.cores, look.memory), (Some(2), Some(memory)));
    }

    #[test]
    fn a_part_that_is_missing_is_nothing() {
        let look = read("look 1\nend\n").expect("read");
        assert_eq!(look, Look::at(Timestamp::UNIX_EPOCH));
        let look = read(&UBUNTU.replace("8 16 5000 7000", "- - - -")).expect("read");
        assert_eq!(look.net, None);
    }

    #[test]
    fn all_gpus_count_together_and_only_when_each_of_them_says_something() {
        let with = |gpu: &str| read(&UBUNTU.replace("g none", gpu)).map(|look| look.gpus);
        let two = with("g 0, 50, 1000, 8000\ng 1, 70, 3000, 8000\ng asked");
        let two = two.expect("read").expect("known");
        assert_eq!((two.count, two.busy), (2, 600));
        assert_eq!(two.memory.used, 4000 * KIB * KIB);
        for unread in [
            "g unread",
            "g asked",
            "g 0, [N/A], 1000, 8000\ng asked",
            "g 0, [N/A], 1000, 8000\ng 1, 5, 1000, 8000\ng asked",
            "g NVIDIA-SMI has failed\ng asked",
            // It broke off before all of them had said something.
            "g 0, 50, 1000, 8000",
        ] {
            assert_eq!(with(unread), Ok(None), "{unread}");
        }
    }

    #[test]
    fn what_no_script_of_ours_prints_is_refused() {
        for wrong in [
            String::new(),
            UBUNTU.replace("look 1", "look 2"),
            UBUNTU.replace("end\n", ""),
            UBUNTU.replace("h 4", "h four"),
            UBUNTU.replace("h 4", "h 4294967295"),
            UBUNTU.replace("5000 7000", "99999999999999999999999 7000"),
            UBUNTU.replace("g none", "g 64, 1, 1, 1\ng asked"),
            UBUNTU.replace("g none", "g 0, 101, 1, 1\ng asked"),
            UBUNTU.replace("disk 100000000", "disk 18014398509481983"),
            UBUNTU.replace("h 4", &format!("h {}", " ".repeat(5000))),
            UBUNTU.replace("g none", "hello there"),
            UBUNTU.replace("g none", "\u{1b}[31mg none"),
            format!("{UBUNTU}more\n"),
            UBUNTU.replace("g none", &"g none\n".repeat(20_000)),
        ] {
            let why = read(&wrong).expect_err(&wrong);
            assert!(!why.contains('\u{1b}') && !why.contains("hello"), "{why}");
        }
    }
}
