//! One look at a server that is in use: how busy it is and what is in use there. It is a short script over the
//! server's own ssh, with the same shell as the samples of a run (`counters/`), and nothing is installed there.

mod read;

use anyrig_types::{
    cause::{Cause, Refusal},
    look::Look,
    words::clean,
};
use jiff::Timestamp;

use crate::{Access, Host, counters::SHELL};

/// What stands around the counters. It prints one line for each thing that it could read, and nothing for what it
/// could not, so that a missing answer is never taken for a zero.
const BEGIN: &str = "exec 2>/dev/null\nm() { echo \"$1\"; }\n";
const REST: &str = r#"echo 'look 1'
if [ -r "$proc/uptime" ]; then
  p; r s
  if i; then
    nvidia-smi $Q | while read -r x; do m "g $x"; done
    m 'g asked'
  fi
fi
df -Pk / | while read -r d s v w; do
  case $s in ''|*[!0-9]*) ;; *) echo "disk $s $v";; esac
done
echo end
"#;

/// What a server answered to a look. Nothing of it is believed before it is read.
#[derive(Debug)]
pub struct Load(Vec<u8>);

/// The way to a server that may be looked at. It borrows nothing, so several can be asked at once.
#[derive(Debug)]
pub struct Looker(Access);

impl Host<'_> {
    /// The way to look at this server. It asks nobody. A server that no ssh reaches is refused, because only its
    /// provider leads there, and each contact keeps a machine awake that would end when nobody uses it. One that
    /// has not proved its end is refused too, as for all work.
    pub fn to_look(&self) -> Result<Looker, Refusal> {
        self.end()?;
        if self.record.server().is_some_and(|server| server.is_linked) {
            return Err(self.never_looks());
        }
        if let Some(own) = self.entry() {
            return Ok(Looker(Access::to_own(self.home, &own.way, self.limits)));
        }
        let ssh = Access::new(self.home, &self.record.id, self.limits);
        if ssh.is_pointed() {
            Ok(Looker(ssh))
        } else {
            Err(self.never_looks())
        }
    }

    fn never_looks(&self) -> Refusal {
        let (name, id) = (clean(&self.record.name), &self.record.id);
        Refusal::new(
            Cause::Unsupported,
            format!(
                "Nobody looks at {name} from outside, because no ssh reaches it and a look would keep it awake"
            ),
            format!(
                "See what it does while a command runs there: anyrig exec --sample {id} -- <command>"
            ),
        )
    }
}

impl Looker {
    /// Reads the server's counters once.
    pub async fn load(&self) -> Result<Load, Refusal> {
        // One byte more than it may have, so that an answer that is too long is still told from a whole one.
        let script = [BEGIN, SHELL, REST].concat();
        let said = self.0.step_up_to(read::MOST + 1, &script).await?;
        Ok(Load(said.out))
    }
}

impl Load {
    /// The look at this moment, which is when the answer came.
    pub fn read(&self, at: Timestamp) -> Result<Look, Refusal> {
        read::look(&self.0, at).map_err(|why| {
            Refusal::new(
                Cause::NoConnection,
                format!("What the server says about its load cannot be read: {why}"),
                "Look again. If it stays, report it",
            )
        })
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::process::Command;

    use super::*;

    /// The script as it stands on a server, in each plain shell that is here.
    #[test]
    fn this_computer_is_read_whole_in_every_plain_shell() {
        let script = ["proc=/proc\n", BEGIN, SHELL, REST].concat();
        for shell in ["sh", "dash", "bash"] {
            let Ok(done) = Command::new(shell).args(["-c", &script]).output() else {
                continue;
            };
            let look = Load(done.stdout).read(Timestamp::now()).expect(shell);
            assert!(
                look.up.is_some() && look.disk.is_some(),
                "{shell}: {look:?}"
            );
            // A test can run in a container that does not say its share.
            if let Some(cpu) = look.cpu {
                assert!(cpu.all > cpu.busy, "{shell}: {look:?}");
                assert!(look.cores.is_some() && look.memory.is_some(), "{look:?}");
            }
        }
    }

    /// As on a Mac: what cannot be read is not known, and the rest is there.
    #[test]
    fn a_server_without_counters_says_only_what_it_knows() {
        let script = ["proc=/nowhere\n", BEGIN, SHELL, REST].concat();
        let done = Command::new("sh").args(["-c", &script]).output();
        let look = Load(done.expect("sh starts").stdout).read(Timestamp::now());
        let look = look.expect("read");
        assert_eq!((look.up, look.cpu, look.cores), (None, None, None));
        assert_eq!((look.memory, look.net, look.gpus), (None, None, None));
        assert!(look.disk.is_some());
    }
}
