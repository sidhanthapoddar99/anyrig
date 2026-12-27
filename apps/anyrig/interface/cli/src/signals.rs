//! Being told to stop: Ctrl+C, the signal that a service manager sends, and a terminal that closes.

use std::{
    fs,
    future::poll_fn,
    io,
    os::unix::process::CommandExt,
    process::{self, Command, Stdio},
    task::Poll,
};

use anyrig_types::cause::Refusal;
use tokio::signal::unix::{Signal, SignalKind, signal};

use crate::output::Output;

pub(crate) struct Asked {
    signals: Vec<(SignalKind, Signal)>,
}

impl Asked {
    /// From now on these signals no longer end the program. It has to look for them.
    fn by(kinds: &[SignalKind]) -> io::Result<Self> {
        let signals = kinds.iter().map(|kind| Ok((*kind, signal(*kind)?)));
        Ok(Self {
            signals: signals.collect::<io::Result<_>>()?,
        })
    }

    /// By everything that tells a program to stop.
    pub(crate) fn to_stop() -> io::Result<Self> {
        // Ctrl+C stands last, so that it counts as the second one when it comes together with another.
        let mut kinds = vec![
            SignalKind::terminate(),
            SignalKind::hangup(),
            SignalKind::interrupt(),
        ];
        // Under nohup the work goes on when the terminal closes. Where the system does not say whether it
        // runs under it, a closed terminal ends the program where it stands, and the next start settles what
        // is left.
        let ignored = ignored();
        kinds.retain(|kind| {
            ignored.map_or(*kind != SignalKind::hangup(), |all| {
                (all >> (kind.as_raw_value() - 1)) & 1 == 0
            })
        });
        Self::by(&kinds)
    }

    /// Done once one of them comes.
    pub(crate) async fn comes(&mut self) {
        self.which().await;
    }

    /// The same, and says which one it was.
    async fn which(&mut self) -> SignalKind {
        poll_fn(|cx| {
            for (kind, one) in &mut self.signals {
                if one.poll_recv(cx).is_ready() {
                    return Poll::Ready(*kind);
                }
            }
            Poll::Pending
        })
        .await
    }
}

/// Calls `asked` each time, also while the command is at work. A refusal that it gives back is the
/// program's last word.
///
/// Only Ctrl+C asks a second time. A terminal that closes says so more than once, through the system and
/// through its shell, and a program that took that for "at once" would leave its server behind.
pub(crate) fn watch(
    output: Output,
    mut asked: impl FnMut() -> Option<Refusal> + Send + 'static,
) -> Result<(), Refusal> {
    let mut signals = Asked::to_stop()
        .map_err(|e| Refusal::internal(format!("Ctrl+C cannot be watched for: {e}")))?;
    tokio::spawn(async move {
        let mut is_asked = false;
        loop {
            let by = signals.which().await;
            if is_asked && by != SignalKind::interrupt() {
                continue;
            }
            is_asked = true;
            if let Some(refusal) = asked() {
                let code = output.code(refusal.cause);
                let _ = output.refuse(refusal);
                process::exit(code.into());
            }
        }
    });
    Ok(())
}

/// The signals that whoever started this program told it to ignore, one bit for each. Linux has a file that says it.
/// Elsewhere, such as on a Mac, a program that inherits them has to show it.
fn ignored() -> Option<u64> {
    by_the_kernel().or_else(by_a_trial)
}

fn by_the_kernel() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|line| line.strip_prefix("SigIgn:"));
    u64::from_str_radix(line?.trim(), 16).ok()
}

/// Sends each of the signals that count here to a shell of its own. One that ignores it lives on and says so. This has
/// to come before the program listens for any of them, because what it listens for is not inherited.
fn by_a_trial() -> Option<u64> {
    const TRIAL: &str = "for s in 1 15 2; do sh -c 'kill -$1 $$; echo $1' sh $s; done; echo done";
    let mut shell = Command::new("/bin/sh");
    // In a group of its own, so that a Ctrl+C at this moment reaches only the program itself.
    shell.args(["-c", TRIAL]).process_group(0);
    shell.stdin(Stdio::null()).stderr(Stdio::null());
    let said = String::from_utf8(shell.output().ok()?.stdout).ok()?;
    let mut signals = said.strip_suffix("done\n")?.lines();
    signals.try_fold(0, |all, one| {
        let one = one.parse::<u32>().ok()?.checked_sub(1)?;
        Some(all | 1_u64.checked_shl(one)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test may run where some of them are ignored, such as in the background of a shell.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_trial_shows_the_same_ignored_signals_as_the_kernel() {
        let counts = [1, 2, 15].map(|signal| 1_u64 << (signal - 1));
        let counts = counts.iter().sum::<u64>();
        let kernel = by_the_kernel().expect("Linux says it");
        assert_eq!(by_a_trial(), Some(kernel & counts));
    }

    /// Without an answer a terminal that closes would end the program at once, and leave its server up.
    #[test]
    fn this_system_shows_which_signals_are_ignored() {
        assert!(ignored().is_some());
    }
}
