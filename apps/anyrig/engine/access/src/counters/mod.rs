//! What the kernel of a server counts, and what is in use there: one piece of plain shell that reads it, and one
//! place that understands it.
//!
//! The samples of a run (`samples/`) and a look at a server (`look/`) both come through here, so the two can never
//! mean something else by the same number. The server only sends what was counted. What that says about a time is
//! worked out on this computer, so a reading that is lost makes a gap and no wrong number.

use anyrig_types::look::{Cpu, Filled, GpuLook};

/// Defines the functions that read it. Each one says what it found with `m`, which whoever puts this into a script
/// has to define. It reads under `/proc` and `/sys` and changes nothing.
///
/// - `p` says how large the server is, and picks its disks and its network devices. What only stands for another
///   one, such as a volume group or a bridge, would count everything twice. In a container `/proc` shows the whole
///   host, so it also says which share of that the container has, or that nobody can tell.
/// - `r` says what was counted since the server started, behind the word that it was given. A dash stands for what
///   the server does not count.
/// - `i` is true when there is a program that knows the GPUs, which is asked with the words in `Q`. Otherwise it says
///   whether there is none, or one that nothing here can ask. A card of NVIDIA or AMD and a chip of Google's are
///   the second.
///
/// It never reads the name, the words or the variables of a process, because a secret can stand there.
pub(crate) const SHELL: &str = r#"p() {
  n=0 D= N= B= t= C=/sys/fs/cgroup
  while read -r k v; do case $k in cpu) ;; cpu*) n=$((n+1));; *) break;; esac; done </proc/stat
  read -r k t v </proc/meminfo
  for x in /sys/block/*; do
    case ${x##*/} in
      loop*|ram*|zram*|dm-*|md*|zd*|sr*|fd*|nbd*|nvme*c*n*) ;;
      *) [ -r "$x/stat" ] && D="$D $x/stat";;
    esac
  done
  for x in /sys/class/net/*; do
    [ -e "$x/device" ] && [ ! -e "$x/master/device" ] && N="$N $x/statistics"
  done
  [ -n "$N" ] || for x in /sys/class/net/*; do
    [ "$x" = /sys/class/net/lo ] || [ ! -r "$x/statistics/rx_bytes" ] || N="$N $x/statistics"
  done
  x=whole
  if [ -r $C/memory.current ]; then
    B=1 a=max b=100000 c=max
    read -r a b v <$C/cpu.max
    read -r c v <$C/memory.max
    x="$a $b $(nproc || echo 0) $c"
  elif [ -e /.dockerenv ] || [ -e /run/.containerenv ]; then
    x=unread
  else
    while read -r v; do
      case $v in *docker*|*kubepods*|*containerd*|*libpod*|*lxc*) x=unread; break;; esac
    done </proc/1/cgroup
  fi
  m "h $n $t $x"
}
r() {
  read -r u v </proc/uptime && read -r v a b c d e f h i v </proc/stat || return
  while read -r k v w; do
    case $k in MemFree:) y=$v;; MemAvailable:) y=$v; break;; esac
  done </proc/meminfo
  o=- z=- q=- s=- x=
  [ -z "$D" ] || {
    o=0 z=0
    for x in $D; do read -r v v g v v v j v <"$x" && o=$((o+g)) z=$((z+j)); done
  }
  [ -z "$N" ] || {
    q=0 s=0
    for x in $N; do
      read -r v <"$x/rx_bytes" && q=$((q+v))
      read -r v <"$x/tx_bytes" && s=$((s+v))
    done
  }
  x=
  [ -z "$B" ] || {
    g=- j=- x=0
    while read -r k v; do [ "$k" = usage_usec ] && g=$v && break; done <$C/cpu.stat
    read -r j <$C/memory.current
    while read -r k v; do [ "$k" = inactive_file ] && x=$v && break; done <$C/memory.stat
    x=" $g $j $x"
  }
  m "$1 $u $a $b $c $d $e $f $h $i $y $o $z $q $s$x"
}
i() {
  command -v nvidia-smi >/dev/null && return
  x=none
  [ ! -e /dev/accel0 ] && [ ! -e /dev/kfd ] || x=unread
  for y in /sys/bus/pci/devices/*; do
    read -r v <"$y/class" || continue
    case $v in 0x03*|0x12*) ;; *) continue;; esac
    read -r v <"$y/vendor"
    case $v in 0x10de|0x1002) x=unread;; esac
  done
  m "g $x"
  return 1
}
Q='--query-gpu=index,utilization.gpu,memory.used,memory.total --format=csv,noheader,nounits'
"#;

const KIB: u64 = 1024;
/// Linux counts what a disk moved in parts of this size, whatever the disk itself does.
const SECTOR: u64 = 512;
/// No server has more cores than Linux can count, or this much memory. What says so is no server's answer, and the
/// sums behind it would not fit.
const MOST_CORES: u32 = 8192;
const MOST_MEMORY: u64 = 1 << 50;
/// A count that is larger than this cannot be kept, and no server gets there in a thousand years.
const MOST_COUNTED: u64 = 1 << 62;
/// The most GPUs of one server.
pub(crate) const MOST_GPUS: u8 = 64;

/// One thing that the shell says. All of it is hostile until it is read here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Word {
    Size(Size),
    /// What was counted so far. True for the reading after the end of a command.
    Counts(Counts, bool),
    Gpu(u8, OneGpu),
    Gpus(Gpus),
}

/// How large a server is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Size {
    /// Nothing when its kernel names no single core.
    cores: Option<u32>,
    /// Bytes.
    memory: u64,
    share: Share,
}

/// What a server may use of the machine whose numbers it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Share {
    Whole,
    /// It is a container, and nothing says how much of its host it may use.
    Unread,
    Of {
        /// Thousandths of a core. Nothing without a limit.
        limit: Option<u64>,
        /// Bytes. Nothing without a limit.
        memory: Option<u64>,
    },
}

/// What was counted since the server started, and what is in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Counts {
    /// Hundredths of a second since the server started.
    pub(crate) at: u64,
    cpu: Cpu,
    /// Bytes that a program could still get.
    free: u64,
    /// Bytes. Nothing for what the server does not count, here and below.
    pub(crate) disk_read: Option<u64>,
    pub(crate) disk_written: Option<u64>,
    pub(crate) received: Option<u64>,
    pub(crate) sent: Option<u64>,
    /// Of a container: millionths of a second that its programs worked, and the bytes that they use.
    of_share: Option<(Option<u64>, Option<u64>)>,
}

/// What one GPU says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OneGpu {
    /// Hundredths.
    pub(crate) busy: u32,
    /// Bytes.
    pub(crate) used: u64,
    pub(crate) total: u64,
}

/// What is said of all GPUs together. "It has none" and "nobody can tell" are two answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gpus {
    None,
    /// It has some, or may have some, and one at least does not say what it does.
    Unread,
    /// Every one of them was asked, and all that they said stands before this.
    Asked,
}

/// All GPUs together. Nothing without one.
pub(crate) fn together<'a>(all: impl Iterator<Item = &'a OneGpu>) -> Option<GpuLook> {
    let (mut count, mut busy) = (0, 0);
    let mut memory = Filled { used: 0, total: 0 };
    for one in all {
        count += 1;
        // Thousandths, out of hundredths.
        busy += one.busy * 10;
        memory.used += one.used;
        memory.total += one.total;
    }
    Some(GpuLook {
        count,
        busy: busy.checked_div(count)?,
        memory,
    })
}

impl Word {
    /// Nothing for what the shell above does not say.
    pub(crate) fn of(text: &str) -> Option<Self> {
        let (kind, rest) = text.split_once(' ')?;
        match kind {
            "h" => Size::of(rest).map(Self::Size),
            "s" | "e" => Some(Self::Counts(Counts::of(rest)?, kind == "e")),
            "g" => gpu(rest),
            _ => None,
        }
    }
}

fn gpu(text: &str) -> Option<Word> {
    match text {
        "none" => return Some(Word::Gpus(Gpus::None)),
        "unread" => return Some(Word::Gpus(Gpus::Unread)),
        "asked" => return Some(Word::Gpus(Gpus::Asked)),
        _ => {}
    }
    let words: Vec<_> = text.split(',').map(str::trim).collect();
    let [index, busy, used, total] = words.as_slice() else {
        // The program printed a sentence, such as that it cannot talk to its driver.
        return Some(Word::Gpus(Gpus::Unread));
    };
    let index = index.parse().ok().filter(|index| *index < MOST_GPUS)?;
    let bytes = |word: &str| {
        let mib = word.parse::<u32>().ok()?;
        Some(u64::from(mib) * KIB * KIB)
    };
    let said = busy.parse::<u32>().ok().zip(bytes(used).zip(bytes(total)));
    let Some((busy, (used, total))) = said else {
        // Some cards do not say how busy they are.
        return Some(Word::Gpus(Gpus::Unread));
    };
    (busy <= 100).then_some(Word::Gpu(index, OneGpu { busy, used, total }))
}

fn count(word: &str) -> Option<u64> {
    word.parse().ok().filter(|count| *count <= MOST_COUNTED)
}

/// Nothing for a dash, and an error for what is neither that nor a count.
fn if_counted(word: &str) -> Result<Option<u64>, ()> {
    match word {
        "-" => Ok(None),
        word => count(word).map(Some).ok_or(()),
    }
}

impl Size {
    fn of(text: &str) -> Option<Self> {
        let words: Vec<_> = text.split(' ').collect();
        let (cores, memory, share) = match words.as_slice() {
            [cores, memory, "whole"] => (cores, memory, Share::Whole),
            [cores, memory, "unread"] => (cores, memory, Share::Unread),
            [cores, memory, quota, period, usable, most] => {
                (cores, memory, share(quota, period, usable, most)?)
            }
            _ => return None,
        };
        let memory = count(memory)?.checked_mul(KIB)?;
        Some(Self {
            cores: some_cores(cores)?,
            memory: Some(memory).filter(|memory| *memory <= MOST_MEMORY)?,
            share,
        })
    }

    /// The cores that it may use, rounded up.
    pub(crate) fn cores(&self) -> Option<u32> {
        match self.share {
            Share::Of {
                limit: Some(limit), ..
            } => u32::try_from(limit.div_ceil(1000)).ok(),
            Share::Whole | Share::Unread | Share::Of { limit: None, .. } => self.cores,
        }
    }

    /// The bytes that it may use.
    pub(crate) fn memory(&self) -> u64 {
        match self.share {
            Share::Of {
                memory: Some(memory),
                ..
            } => memory.min(self.memory),
            Share::Whole | Share::Unread | Share::Of { memory: None, .. } => self.memory,
        }
    }

    /// Whether every number is that of the machine below, because nobody can tell which share of it this one has.
    pub(crate) const fn is_of_the_host(&self) -> bool {
        matches!(self.share, Share::Unread)
    }
}

/// None is not known, and too many are no answer.
fn some_cores(word: &str) -> Option<Option<u32>> {
    let cores = word.parse::<u32>().ok().filter(|its| *its <= MOST_CORES)?;
    Some((cores > 0).then_some(cores))
}

fn share(quota: &str, period: &str, usable: &str, most: &str) -> Option<Share> {
    let or_none = |word: &str| match word {
        "max" => Some(None),
        word => count(word).map(Some),
    };
    let period = count(period).filter(|period| *period > 0)?;
    let quota = match or_none(quota)? {
        Some(quota) => Some(quota.checked_mul(1000)? / period).filter(|limit| *limit > 0),
        None => None,
    };
    // It can have a limit, or be tied to some of the cores, or both.
    let usable = some_cores(usable)?.map(|cores| u64::from(cores) * 1000);
    let limit = quota.into_iter().chain(usable).min();
    Some(Share::Of {
        limit: limit.map(|limit| limit.min(u64::from(MOST_CORES) * 1000)),
        memory: or_none(most)?,
    })
}

impl Counts {
    fn of(text: &str) -> Option<Self> {
        let (at, rest) = text.split_once(' ')?;
        let (seconds, parts) = at.split_once('.')?;
        let parts: u8 = parts.parse().ok().filter(|_| parts.len() == 2)?;
        let at = u64::from(seconds.parse::<u32>().ok()?) * 100 + u64::from(parts);
        let words: Vec<_> = rest.split(' ').collect();
        let (words, of_share) = match words.as_slice() {
            [words @ .., busy, used, cached] if words.len() == 13 => {
                let (busy, used) = (if_counted(busy).ok()?, if_counted(used).ok()?);
                // Files that were only read can go at any moment, so they are not in use.
                let cached = count(cached)?;
                let used = used.map(|used| used.saturating_sub(cached));
                (words, Some((busy, used)))
            }
            words => (words, None),
        };
        let [ticks @ .., free, disk_read, disk_written, received, sent] = words else {
            return None;
        };
        let bytes = |word: &str| match if_counted(word).ok()? {
            Some(sectors) => Some(Some(sectors.checked_mul(SECTOR)?)),
            None => Some(None),
        };
        Some(Self {
            at,
            cpu: cpu(ticks)?,
            free: count(free)?.checked_mul(KIB)?,
            disk_read: bytes(disk_read)?,
            disk_written: bytes(disk_written)?,
            received: if_counted(received).ok()?,
            sent: if_counted(sent).ok()?,
            of_share,
        })
    }

    /// What all cores together worked and could have worked since the server started. For a container it is its own
    /// share of that. Nothing when it does not say it.
    pub(crate) fn cpu(&self, size: &Size) -> Option<Cpu> {
        let Some((busy, _)) = self.of_share else {
            return Some(self.cpu);
        };
        let limit = match size.share {
            Share::Of { limit, .. } => limit,
            Share::Whole | Share::Unread => None,
        };
        let limit = limit.or_else(|| size.cores.map(|cores| u64::from(cores) * 1000))?;
        // Both in millionths of a second of one core.
        let all = u128::from(self.at) * 10_000 * u128::from(limit) / 1000;
        Some(Cpu {
            busy: busy?,
            all: u64::try_from(all).ok()?,
        })
    }

    /// The bytes in use. For a container its own.
    pub(crate) fn used(&self, size: &Size) -> Option<u64> {
        match self.of_share {
            Some((_, used)) => used,
            None => Some(size.memory.saturating_sub(self.free)),
        }
    }
}

/// The first eight counts of the kernel. What it adds behind them is part of those already. Waiting for a disk is no
/// work, and what the machine below gave to somebody else was none of this server.
fn cpu(words: &[&str]) -> Option<Cpu> {
    let ticks: Option<Vec<u64>> = words.iter().map(|word| count(word)).collect();
    let [user, nice, system, idle, waits, irq, soft, stolen] = ticks?.try_into().ok()?;
    let sum = |ticks: &[u64]| {
        let mut ticks = ticks.iter();
        ticks.try_fold(0_u64, |sum, count| sum.checked_add(*count))
    };
    let busy = sum(&[user, nice, system, irq, soft])?;
    let all = sum(&[busy, idle, waits, stolen])?;
    (all <= MOST_COUNTED).then_some(Cpu { busy, all })
}

#[cfg(test)]
mod tests;
