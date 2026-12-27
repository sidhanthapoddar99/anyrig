//! Ending a command on the server with everything that it started, now or after a limit.

use std::time::Duration;

use anyrig_types::id::RecordId;

use super::{BORN, PROC, left::left_of, remote, word};

/// What the script below prints when nothing is left.
pub(crate) const ALL_GONE: &str = "gone";

/// What it prints when the server has started again since. Nothing of any command from before is left then.
pub(crate) const RESTARTED: &str = "restarted";
/// What it prints where only the group is known and nothing of that is left. A program that left the group may
/// still run, and nobody there can find it.
pub(crate) const GROUP_GONE: &str = "group-gone";
/// What it prints for something that may belong to the command, and that nobody can tell for sure.
pub(crate) const UNKNOWN: &str = "unknown";

/// Whether to end what is left of a command, or only to look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum What {
    Look,
    /// Look until nothing is left, for this long at most. Its limit is ending it.
    Wait(Duration),
    /// Each way to end it may take this long.
    End(Duration),
}

/// Ends a command with everything it started, and prints what is left of it.
///
/// What belongs to it is what is in its session, and what carries its variable, because a program can leave
/// the session. The script itself stays, because it still has to say how the command ended, and what takes the
/// samples is none of the command's and ends with the script. It interrupts them first, as Ctrl+C does in a
/// terminal. What goes on after `wait` is told to end, and what goes on after that is killed. What was started with `sudo` belongs to root, so `sudo` is asked for that one, and only when
/// it needs no password. A server without `/proc`, such as a Mac, only knows the group, so it never says that
/// nothing at all is left.
///
/// `born` says when the script started. When another process has its number by now, or none has, the session of
/// that number may be anybody's. Then only what carries the variable is ended, and the rest is not known.
pub(crate) fn stop(process: u32, born: Option<&str>, run: &RecordId, what: What) -> String {
    remote(stop_script(process, born, run, what).as_bytes())
}

pub(super) fn stop_script(process: u32, born: Option<&str>, run: &RecordId, what: What) -> String {
    let phases = match what {
        What::Look => "l=$(left)".to_owned(),
        What::Wait(most) => waits(most),
        What::End(wait) => phases(wait),
    };
    format!(
        r#"{PROC}p={process}; was={was}; it=1; now=x
{BORN}{left}
if [ -n "$was" ]; then
  if [ -r "$proc/self/stat" ]; then
    read -r b <"$proc/sys/kernel/random/boot_id"
    case $was in "${{b%%-*}}"-*) ;; *) echo {RESTARTED}; exit;; esac
  fi
  now=$(born "$p"); [ "$now" = "$was" ] || it=
fi
{phases}
[ -r "$proc/self/stat" ] || l=${{l:-{GROUP_GONE}}}
echo ${{l:-{ALL_GONE}}}"#,
        was = word(born.unwrap_or_default()),
        left = left_of(run),
    )
}

/// Waits for whoever ends it already. What the last look found is in `l`, here and in [`phases`]: one more look would
/// find what the script itself starts at its end, and take that for a part of the command.
fn waits(most: Duration) -> String {
    format!(
        r#"until=$(($(date +%s)+{}))
while l=$(left); [ -n "$l" ] && [ "$(date +%s)" -le "$until" ]; do sleep 0.1 2>/dev/null || sleep 1; done"#,
        most.as_secs()
    )
}

/// How much longer than its two waits [`phases`] can take. It counts in whole seconds and goes on until the last one is
/// over, so each of its seven steps can take one more, and the last one waits for one itself.
pub(crate) const KILLING: Duration = Duration::from_secs(8);

/// Tells what is left to end, each time in a harder way.
fn phases(wait: Duration) -> String {
    let seconds = wait.as_millis().div_ceil(1000).max(1);
    format!(
        r#"tell() {{ kill -s "$1" "$2" || {{ [ -d "/proc/$2" ] && sudo -n kill -s "$1" "$2"; }}; }} 2>/dev/null
for t in INT:{seconds} TERM:{seconds} KILL:0 KILL:0 KILL:0 KILL:0 KILL:1; do
  for i in $(left); do [ "$i" = {UNKNOWN} ] || tell "${{t%:*}}" "$i"; done
  # By the clock, because looking at every process takes a while on a busy server.
  until=$(($(date +%s)+${{t#*:}}))
  while l=$(left); [ -n "$l" ]; do
    [ "$(date +%s)" -le "$until" ] || continue 2
    sleep 0.1 2>/dev/null || sleep 1
  done
  break
done"#
    )
}

/// Tells the watcher that the command begins now. Its limit counts from here on.
pub(super) const COUNT: &str = "kill -s USR1 \"${up#up }\"\n";

/// Starts what ends the command after its limit, and says so when that cannot start. Then nothing runs.
///
/// It stands ready before the command may begin, and counts only from [`COUNT`] on: the word to begin can take longer
/// than a short limit. It stays until the script is gone, because a command that begins late would have no limit.
///
/// It is a small loop beside the command, because that needs no root, works on every system, and is gone with the
/// command when the server starts again. It has a session of its own, or it would end itself, and holds none of
/// the four streams, or the connection would stay open for it.
pub(super) fn start_watcher(run: &RecordId, limit: Duration, wait: Duration) -> String {
    let watcher = format!(
        r#"{PROC}cd /; p=$1; was=$2; it=1; now=x
{BORN}{left}
go=; trap go=1 USR1; kill -s USR1 $$; [ -n "$go" ] || exit 1
go=
[ -n "$was" ] && [ "$(born "$p")" = "$was" ] || exit 1
if [ ! -r "$proc/self/stat" ]; then
  g=$(ps -o pgid= -p $$ | tr -d ' '); [ -n "$g" ] && [ "$g" != "$p" ] || exit 1
fi
end=$(($(date +%s)+{seconds})) || exit 1
echo "up $$"; exec >/dev/null 2>&1
while [ -z "$go" ]; do
  [ "$(born "$p")" = "$was" ] || exit 0
  # Not once the word has come, because that second may be a later one.
  next=$(($(date +%s)+{seconds})); [ -n "$go" ] || end=$next
  sleep 0.1 2>/dev/null || sleep 1
done
while :; do
  now=$(born "$p"); [ "$now" = "$was" ] || it=
  [ -n "$it" ] || [ -n "$(left)" ] || exit 0
  t=$(($end-$(date +%s)))
  [ "$t" -gt 0 ] || break
  [ "$t" -lt 5 ] || t=5
  sleep "$t"
done
[ -z "$it" ] || kill -s USR1 "$p"
while :; do
{phases}
now=$(born "$p"); [ "$now" = "$was" ] || exit 0
sleep 0.1 2>/dev/null || sleep 1
done"#,
        left = left_of(run),
        seconds = limit.as_secs().max(1),
        phases = phases(wait),
    );
    let watcher = word(&watcher);
    format!(
        "late=; trap late=1 USR1\nw={watcher}\n\
         if command -v setsid >/dev/null; then \
         up=$(setsid sh -c \"$w\" anyrig-limit $$ \"$b\" </dev/null 2>/dev/null 3>&- &)\n\
         else up=$(set -m; sh -c \"$w\" anyrig-limit $$ \"$b\" </dev/null 2>/dev/null 3>&- &); fi\n\
         case $up in \"up \"*) ;; *) m no-limit; exit 1;; esac\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It goes on the command line of `ssh`, and the socket of an open connection holds 8 KiB on a Mac.
    #[test]
    fn what_ends_a_command_is_short_enough_for_an_open_connection() {
        let run = "rec_0000000000000000000000000a".parse().expect("an ID");
        let born = "Sun Dec 27 11:29:56 2026";
        let script = stop(
            u32::MAX,
            Some(born),
            &run,
            What::End(Duration::from_secs(5)),
        );
        assert!(script.len() < 7000, "{} bytes", script.len());
    }

    #[test]
    fn whoever_waits_for_the_script_waits_until_its_last_step_is_over() {
        for wait in [0, 400, 1000, 5000].map(Duration::from_millis) {
            let script = phases(wait);
            let line = script
                .lines()
                .find_map(|line| line.strip_prefix("for t in "));
            let steps = line
                .and_then(|line| line.strip_suffix("; do"))
                .expect("the steps");
            let seconds = steps.split(' ').map(|step| {
                let (_, seconds) = step.split_once(':').expect("how long it takes");
                // It goes on until the clock says one more.
                seconds.parse::<u64>().expect("a number") + 1
            });
            // A part of a second counts as a whole one there.
            let waits = wait.as_millis().div_ceil(1000).max(1);
            let waits = Duration::from_secs(u64::try_from(waits).expect("few")) * 2;
            assert_eq!(
                Duration::from_secs(seconds.sum()),
                waits + KILLING,
                "{wait:?}"
            );
        }
    }
}
