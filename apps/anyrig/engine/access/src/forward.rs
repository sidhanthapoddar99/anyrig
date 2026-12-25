//! A port of a server on this computer, for a web app or a database that listens only inside the server.
//!
//! It has a connection of its own: the shared one forbids all forwarding, and a stuck forward must not hold up a
//! command. It listens on 127.0.0.1 here and leads to 127.0.0.1 there, and there is no way to say otherwise.

use std::{
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    process::Stdio,
    time::Duration,
};

use anyrig_base::{files, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};
use jiff::Timestamp;
use tokio::{
    process::Child,
    time::{Instant, sleep},
};

use crate::{
    Host,
    keys::NAME,
    link::no_port,
    tools::{SSH, not_started},
};

/// How often to look whether it listens, and whether the server has reached its end.
const LOOK: Duration = Duration::from_millis(100);

/// Which port leads where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ports {
    /// The one inside the server.
    pub there: u16,
    /// The one on this computer. 0 takes any free one.
    pub here: u16,
}

/// A forward that listens. Dropping it ends it.
pub struct Forward {
    child: Child,
    log: std::path::PathBuf,
    /// The port on this computer.
    pub here: u16,
    /// When a rented server ends by itself, and the forward with it.
    pub ends_at: Option<Timestamp>,
}

impl Forward {
    /// Whether it still listens.
    pub fn is_open(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Host<'_> {
    /// Opens the forward and gives it back once it listens.
    pub async fn forward(&self, ports: Ports, asked: &Asked) -> Result<Forward, Refusal> {
        let ends_at = self.end()?;
        let access = self.over_ssh(|id| no_port(id, ports.there)).await?;
        let here = free_port(ports.here)?;
        // The shared connection first, because it says in clear words why a server cannot be reached.
        access.connect().await?;
        let mut command = access.ssh();
        let log = format!("forward-{here}.log");
        let path = self.home.keys(&self.record.id).join(&log);
        files::write_private(&path, b"")?;
        let way = format!("127.0.0.1:{here}:127.0.0.1:{}", ports.there);
        command
            .args(["-E", &log, "-N", "-o", "ControlPath=none"])
            // What stands on the command line counts before the file, for this one call only.
            .args([
                "-o",
                "ClearAllForwardings=no",
                "-o",
                "ExitOnForwardFailure=yes",
            ])
            .args(["-o", "GatewayPorts=no", "-L", &way, NAME])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Away from the terminal: Ctrl+C is for anyrig, which then ends it.
            .process_group(0)
            .kill_on_drop(true);
        let child = command.spawn().map_err(|e| not_started(SSH, &e))?;
        let mut forward = Forward {
            child,
            log: path,
            here,
            ends_at,
        };
        let until = Instant::now() + self.limits.connect * 2;
        loop {
            if let Ok(Some(_)) = forward.child.try_wait() {
                let said = access.said(&log);
                if said.contains("Address already in use") {
                    return Err(taken(here));
                }
                return Err(access.why(&said));
            }
            let address = SocketAddr::from((Ipv4Addr::LOCALHOST, here));
            if TcpStream::connect_timeout(&address, LOOK).is_ok() {
                return Ok(forward);
            }
            if Instant::now() >= until {
                return Err(access.why(&access.said(&log)));
            }
            tokio::select! {
                () = sleep(LOOK) => {}
                () = asked.reaches(1) => return Err(Refusal::new(
                    Cause::Stopped,
                    "It was told to stop, and no port was opened",
                    "Ask again when you need it",
                )),
            }
        }
    }

    /// Keeps the forward open until it is told to stop, or until the server ends by itself.
    pub async fn keep_forward(&self, mut forward: Forward, asked: &Asked) -> Result<(), Refusal> {
        let name = clean(&self.record.name);
        loop {
            tokio::select! {
                _ = forward.child.wait() => {
                    let said = std::fs::read_to_string(&forward.log).unwrap_or_default();
                    let last = said.lines().rev().find(|line| !line.trim().is_empty());
                    let why = last.map_or_else(String::new, |line| format!(" ({})", clean(line.trim())));
                    return Err(Refusal::new(
                        Cause::ConnectionLost,
                        format!("The connection to {name} broke, and port {} is closed again{why}", forward.here),
                        "Open it again when the server can be reached",
                    ));
                }
                () = asked.reaches(1) => return Ok(()),
                () = sleep(Duration::from_secs(1)) => {}
            }
            // By the clock, because a connection can outlive the end of a server by a minute.
            if forward.ends_at.is_some_and(|end| end <= self.clock.now()) {
                // It may have been extended meanwhile.
                let now = self.store.get(&self.record.id)?;
                let end = match now {
                    Some(anyrig_store::Row::Sound(record)) => {
                        record.server().and_then(|server| server.proved_end)
                    }
                    _ => None,
                };
                match end {
                    Some(end) if end > self.clock.now() => forward.ends_at = Some(end),
                    _ => {
                        return Err(Refusal::new(
                            Cause::NotHealthy,
                            format!("{name} has reached its end, and the port with it"),
                            "Give the next one more time: anyrig extend",
                        ));
                    }
                }
            }
        }
    }
}

impl Drop for Forward {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        let _ = std::fs::remove_file(&self.log);
    }
}

/// The port to listen on, when nobody else has it. `ssh` takes it a moment later, and says so when somebody was
/// faster.
pub fn free_port(here: u16) -> Result<u16, Refusal> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, here)).map_err(|_| taken(here))?;
    let address = listener.local_addr();
    address
        .map(|address| address.port())
        .map_err(|e| Refusal::internal(format!("A free port could not be found: {e}")))
}

fn taken(here: u16) -> Refusal {
    Refusal::new(
        Cause::Usage,
        format!("Port {here} of this computer is taken, or you may not listen on it"),
        "Name another one behind a colon, such as 8080:9090, or 8080:0 for any free one",
    )
}
