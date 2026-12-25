//! Whether a server does nothing, and since when.
//!
//! It takes all four signs together: no command and no copy of anyrig, a quiet CPU, quiet GPUs and a quiet
//! network. One sign alone would call a server idle that only sends a large file, or one whose GPU works while
//! its CPU waits.

use anyrig_types::look::Look;
use jiff::{SignedDuration, Timestamp};

use crate::between::{FAR_FOR_GPU, Gap, Gpu, Stretch, between, stretches};

/// Thousandths of what all cores or all GPUs can do. An empty server with an open ssh connection stays below.
pub const QUIET: u32 = 50;
/// Bytes in a second, both ways together.
pub const QUIET_NET: u64 = 10_000;
/// How long ago somebody may have seen it last for a word about now.
const FRESH: SignedDuration = FAR_FOR_GPU;

/// A time in which a command or a copy of anyrig was open on the server. It has no end while it still is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Work {
    pub from: Timestamp,
    pub to: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Use {
    /// It does something, or did so a short while ago.
    Busy,
    Idle {
        since: Timestamp,
    },
    /// It waits in a pool, which is its work, so it is not idle.
    Waits {
        since: Timestamp,
        pool: String,
    },
    /// It is never shown as idle, and never as busy.
    NotKnown {
        why: String,
    },
}

/// What a time between two looks says.
enum Sign {
    Quiet,
    /// Something was at work until this moment.
    Loud(Timestamp),
    NotKnown(&'static str),
}

/// How the server stands now. `idle_for` is how long it has to do nothing for that.
pub fn standing(looks: &[Look], work: &[Work], idle_for: SignedDuration, now: Timestamp) -> Use {
    let not_known = |why: &str| Use::NotKnown {
        why: why.to_owned(),
    };
    if work.iter().any(|one| one.to.is_none()) {
        return Use::Busy;
    }
    let is_fresh = |at: Timestamp| now.duration_since(at) <= FRESH;
    // Nobody looks at a server while a run on it is sampled, so the end of such a run is the last that was seen.
    let worked_until = work.iter().filter_map(|one| one.to).max();
    let last = looks.last();
    if let Some(until) = worked_until
        && last.is_none_or(|last| until > last.at)
        && is_fresh(until)
    {
        return Use::Busy;
    }
    let Some(last) = last else {
        return not_known("nobody looked at it yet");
    };
    if !is_fresh(last.at) {
        return not_known("nobody looked at it in the last minutes");
    }
    // Until here everything was quiet, back from now.
    let mut quiet_from = last.at;
    let is_long = |from: Timestamp| now.duration_since(from) >= idle_for;
    let mut why = "it was not watched for long enough yet";
    for (a, b) in stretches(looks).rev() {
        match sign(&a, &b, work) {
            Sign::Quiet => quiet_from = a.at,
            Sign::Loud(until) => {
                return if is_long(until) {
                    Use::Idle { since: until }
                } else {
                    Use::Busy
                };
            }
            Sign::NotKnown(reason) => {
                why = reason;
                break;
            }
        }
    }
    if is_long(quiet_from) {
        Use::Idle { since: quiet_from }
    } else {
        not_known(why)
    }
}

/// Every time in which the server did nothing for at least `idle_for`, first to last.
pub fn quiet_times(
    looks: &[Look],
    work: &[Work],
    idle_for: SignedDuration,
) -> Vec<(Timestamp, Timestamp)> {
    let mut times: Vec<(Timestamp, Timestamp)> = Vec::new();
    for (a, b) in stretches(looks) {
        if !matches!(sign(&a, &b, work), Sign::Quiet) {
            continue;
        }
        match times.last_mut() {
            Some((_, to)) if *to == a.at => *to = b.at,
            _ => times.push((a.at, b.at)),
        }
    }
    times.retain(|(from, to)| to.duration_since(*from) >= idle_for);
    times
}

fn sign(a: &Look, b: &Look, work: &[Work]) -> Sign {
    let worked = work
        .iter()
        .filter(|one| one.from < b.at && one.to.is_none_or(|to| to > a.at));
    let worked = worked.map(|one| one.to.unwrap_or(b.at)).max();
    let stretch = match between(a, b) {
        Ok(stretch) => stretch,
        // A server that starts does something, so the count begins there.
        Err(Gap::Reboot(at)) => return Sign::Loud(at),
        // Work that ended right before the second look, such as a long run that was sampled.
        Err(_) if worked.is_some_and(|until| b.at.duration_since(until) <= FRESH) => {
            return Sign::Loud(b.at);
        }
        Err(Gap::NobodyLooked) => return Sign::NotKnown("nobody looked at it for a while"),
        Err(Gap::NotKnown) => return Sign::NotKnown("it does not say since when it runs"),
    };
    let load = of_load(&stretch);
    if let Some(until) = worked {
        // Was it quiet all the same, the work ended there. Otherwise nobody can tell what came behind it.
        let is_quiet = matches!(load, Sign::Quiet);
        let until = if is_quiet { until } else { stretch.to };
        return Sign::Loud(until.min(stretch.to));
    }
    load
}

/// One loud sign is enough for work, and it takes every quiet one for none.
fn of_load(stretch: &Stretch) -> Sign {
    let is_loud = stretch.cpu.is_some_and(|cpu| cpu >= QUIET)
        || stretch.net().is_some_and(|net| net >= QUIET_NET)
        || matches!(stretch.gpu, Gpu::Seen { busy, .. } if busy >= QUIET);
    if is_loud {
        return Sign::Loud(stretch.to);
    }
    if stretch.cpu.is_none() {
        return Sign::NotKnown("nobody can tell what its CPU does");
    }
    if stretch.net().is_none() {
        return Sign::NotKnown("nobody can tell what goes over its network");
    }
    match stretch.gpu {
        Gpu::None | Gpu::Seen { .. } => Sign::Quiet,
        Gpu::TooFar => Sign::NotKnown("nobody looked at its GPU for a while"),
        Gpu::Unread => Sign::NotKnown("nobody can tell what its GPU does"),
    }
}

#[cfg(test)]
mod tests {
    use anyrig_types::look::{Filled, GpuLook};

    use super::*;
    use crate::between::tests::{at, look};

    const HOUR: SignedDuration = SignedDuration::from_hours(1);

    /// Looks every `step` minutes from minute 10 on, with a GPU or without.
    fn quiet(step: usize, until: i64, has_gpu: bool) -> Vec<Look> {
        let one = |minute| Look {
            gpus: Some(if has_gpu {
                GpuLook {
                    count: 1,
                    busy: 0,
                    memory: Filled { used: 0, total: 1 },
                }
            } else {
                GpuLook::NONE
            }),
            ..look(minute, 0, 0)
        };
        (10..=until).step_by(step).map(one).collect()
    }

    #[test]
    fn a_server_is_idle_only_when_every_sign_was_seen_for_the_whole_time() {
        let idle = Use::Idle { since: at(10) };
        assert_eq!(standing(&quiet(1, 90, false), &[], HOUR, at(90)), idle);
        assert_eq!(standing(&quiet(1, 90, true), &[], HOUR, at(90)), idle);
        let not_known = |all: Use| assert!(matches!(all, Use::NotKnown { .. }), "{all:?}");
        // Too short, too old, nobody at all, and a GPU that nobody saw for 20 minutes.
        not_known(standing(&quiet(1, 40, false), &[], HOUR, at(40)));
        not_known(standing(&quiet(1, 90, false), &[], HOUR, at(100)));
        not_known(standing(&[], &[], HOUR, at(100)));
        not_known(standing(&quiet(20, 90, true), &[], HOUR, at(90)));
        // Without a GPU the counters are enough.
        assert_eq!(standing(&quiet(20, 90, false), &[], HOUR, at(90)), idle);
        let mut unread = quiet(1, 90, false);
        unread[79].gpus = None;
        not_known(standing(&unread, &[], HOUR, at(90)));
    }

    #[test]
    fn a_look_right_after_another_ends_no_idle_time() {
        let mut looks = quiet(1, 90, true);
        let now = at(90) + SignedDuration::from_secs(1);
        // All that it saw is the look itself.
        let gpus = looks[80].gpus;
        looks.push(Look {
            at: now,
            gpus,
            ..look(90, 50, 50_000)
        });
        let idle = Use::Idle { since: at(10) };
        assert_eq!(standing(&looks, &[], HOUR, now), idle);
        assert_eq!(quiet_times(&looks, &[], HOUR), [(at(10), at(90))]);
        // A GPU at work is work all the same.
        let gpus = gpus.map(|gpus| GpuLook { busy: 900, ..gpus });
        looks[81].gpus = gpus;
        assert_eq!(standing(&looks, &[], HOUR, now), Use::Busy);
    }

    #[test]
    fn work_and_traffic_and_a_reboot_begin_the_count_again() {
        let looks = quiet(1, 90, false);
        let open = Work {
            from: at(20),
            to: None,
        };
        assert_eq!(standing(&looks, &[open], HOUR, at(90)), Use::Busy);
        let ended = |minute| Work {
            from: at(12),
            to: Some(at(minute)),
        };
        assert_eq!(standing(&looks, &[ended(60)], HOUR, at(90)), Use::Busy);
        let idle = Use::Idle { since: at(25) };
        assert_eq!(standing(&looks, &[ended(25)], HOUR, at(90)), idle);
        // It only sends: 100 kB a second.
        let sends: Vec<_> = (10..=90)
            .map(|minute| look(minute, 0, minute.unsigned_abs() * 6_000_000))
            .collect();
        assert_eq!(standing(&sends, &[], HOUR, at(90)), Use::Busy);
        let mut anew = quiet(1, 60, false);
        anew.extend((1..=30).map(|minute| Look {
            at: at(60 + minute),
            ..look(minute, 0, 0)
        }));
        assert_eq!(standing(&anew, &[], HOUR, at(90)), Use::Busy);
    }

    #[test]
    fn a_long_run_that_nobody_looked_at_is_work_until_its_end() {
        // It was sampled for three hours, so there is no look between minute 20 and minute 202.
        let mut looks = quiet(5, 20, false);
        let ran = |to| Work {
            from: at(20),
            to: Some(at(to)),
        };
        assert_eq!(standing(&looks, &[ran(200)], HOUR, at(203)), Use::Busy);
        looks.push(look(202, 0, 0));
        assert_eq!(standing(&looks, &[ran(200)], HOUR, at(203)), Use::Busy);
        // Nobody knows what came behind work that ended long before the next look.
        let its = standing(&looks, &[ran(100)], HOUR, at(203));
        assert!(matches!(its, Use::NotKnown { .. }), "{its:?}");
        looks.extend((203..=262).map(|minute| look(minute, 0, 0)));
        let idle = Use::Idle { since: at(202) };
        assert_eq!(standing(&looks, &[ran(200)], HOUR, at(262)), idle);
        // Work that ended an hour ago and no look since then says nothing about now.
        let its = standing(&[], &[ran(100)], HOUR, at(160));
        assert!(matches!(its, Use::NotKnown { .. }), "{its:?}");
    }

    #[test]
    fn only_a_quiet_time_that_is_long_enough_counts() {
        let looks = quiet(1, 200, false);
        let work = Work {
            from: at(40),
            to: Some(at(50)),
        };
        assert_eq!(quiet_times(&looks, &[work], HOUR), [(at(50), at(200))]);
    }
}
