//! Being told to stop: Ctrl+C, the signal that a service manager sends, and a terminal that closes.

use std::{
    fs,
    future::poll_fn,
    io,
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

/// The signals that whoever started this program told it to ignore, one bit for each. Linux has a file that says it,
/// and elsewhere, such as on a Mac, `ps` does.
fn ignored() -> Option<u64> {
    by_the_kernel().or_else(by_ps)
}

fn by_the_kernel() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|line| line.strip_prefix("SigIgn:"));
    u64::from_str_radix(line?.trim(), 16).ok()
}

fn by_ps() -> Option<u64> {
    let mut ps = Command::new("/bin/ps");
    ps.args(["-o", "ignored=", "-p", &process::id().to_string()]);
    let said = ps
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let said = String::from_utf8(said.stdout).ok()?;
    u64::from_str_radix(said.trim(), 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both ways to ask have to agree where there are both.
    #[cfg(target_os = "linux")]
    #[test]
    fn ps_names_the_same_ignored_signals_as_the_kernel() {
        assert!(by_the_kernel().is_some());
        assert_eq!(by_ps(), by_the_kernel());
    }

    /// Without an answer a terminal that closes would end the program at once, and leave its server up.
    #[test]
    fn this_system_says_which_signals_are_ignored() {
        assert!(ignored().is_some());
    }
}
