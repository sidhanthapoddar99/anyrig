//! Being told to stop: Ctrl+C, the signal that a service manager sends, and a terminal that closes.

use std::{fs, future::poll_fn, io, process, task::Poll};

use anyrig_types::cause::Refusal;
use tokio::signal::unix::{Signal, SignalKind, signal};

use crate::output::Output;

pub(crate) struct Asked {
    signals: Vec<Signal>,
}

impl Asked {
    /// From now on these signals no longer end the program. It has to look for them.
    fn by(kinds: &[SignalKind]) -> io::Result<Self> {
        let signals = kinds.iter().map(|kind| signal(*kind));
        Ok(Self {
            signals: signals.collect::<io::Result<_>>()?,
        })
    }

    /// By everything that tells a program to stop.
    pub(crate) fn to_stop() -> io::Result<Self> {
        let mut kinds = vec![
            SignalKind::interrupt(),
            SignalKind::terminate(),
            SignalKind::hangup(),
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
        poll_fn(|cx| {
            let mut all = self.signals.iter_mut();
            if all.any(|one| one.poll_recv(cx).is_ready()) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }
}

/// Calls `asked` each time, also while the command is at work. A refusal that it gives back is the
/// program's last word.
pub(crate) fn watch(
    output: Output,
    mut asked: impl FnMut() -> Option<Refusal> + Send + 'static,
) -> Result<(), Refusal> {
    let mut signals = Asked::to_stop()
        .map_err(|e| Refusal::internal(format!("Ctrl+C cannot be watched for: {e}")))?;
    tokio::spawn(async move {
        loop {
            signals.comes().await;
            if let Some(refusal) = asked() {
                let code = output.code(refusal.cause);
                let _ = output.refuse(refusal);
                process::exit(code.into());
            }
        }
    });
    Ok(())
}

/// The signals that whoever started this program told it to ignore, one bit for each. Only Linux says it.
fn ignored() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|line| line.strip_prefix("SigIgn:"));
    u64::from_str_radix(line?.trim(), 16).ok()
}
