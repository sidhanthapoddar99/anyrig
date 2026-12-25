//! A way from a port of this computer to a port on a server, for as long as somebody holds it.
//!
//! It is an ssh of its own and not the shared connection, because that one closes after a quiet time and is
//! replaced when it is slow, and every open request would break with it. It listens on 127.0.0.1 and nowhere
//! else, and there is no way to ask for another address, because what stands behind it has no lock.

use std::{
    net::{Ipv4Addr, SocketAddr, TcpListener},
    process::Stdio,
    time::Duration,
};

use anyrig_types::cause::{Cause, Refusal};
use tokio::{net::TcpStream, process::Child, time::sleep};

use crate::{
    Host,
    keys::NAME,
    tools::{SSH, not_started},
};

/// What `ssh` says about the door, beside the server's keys.
const LOG: &str = "door.log";
const LOOK: Duration = Duration::from_millis(100);

/// An open way. Dropping it closes it, and its `ssh` ends.
#[derive(Debug)]
pub struct Door {
    child: Child,
    /// The port on this computer.
    pub here: u16,
}

impl Door {
    /// Whether its `ssh` still runs.
    pub fn is_open(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Ends its `ssh` and waits until it is gone, so that none is left when the program ends.
    pub async fn close(mut self) {
        let _ = self.child.kill().await;
    }
}

/// A port that nobody uses at this moment.
fn free_port() -> Result<u16, Refusal> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0));
    let port = listener.and_then(|listener| listener.local_addr());
    port.map(|at| at.port())
        .map_err(|e| Refusal::internal(format!("No port of this computer is free: {e}")))
}

fn is_free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

/// The refusal for a port that something else has.
fn taken(port: u16) -> Refusal {
    Refusal::new(
        Cause::Usage,
        format!("Port {port} of this computer is in use by another program"),
        "Name another one with --port-here, or leave it out for any free one",
    )
}

/// Refuses a port of this computer that something else has, before anything is started for it.
pub(crate) fn check_port(port: u16) -> Result<(), Refusal> {
    if is_free(port) {
        Ok(())
    } else {
        Err(taken(port))
    }
}

impl Door {
    /// Whether this port can be used here.
    pub fn check(port: u16) -> Result<(), Refusal> {
        check_port(port)
    }
}

impl Host<'_> {
    /// Opens a way from `here`, or from any free port, to `there` on the server's own 127.0.0.1. It comes back
    /// once the port here answers.
    pub async fn door(&self, here: Option<u16>, there: u16) -> Result<Door, Refusal> {
        self.end()?;
        let here = match here {
            Some(port) => {
                check_port(port)?;
                port
            }
            None => free_port()?,
        };
        let access = self.access();
        // It says why nobody can log in with better words than a port that never opens.
        access.answers().await?;
        let mut command = access.ssh();
        command
            .args(["-E", LOG, "-N"])
            // Its own connection. The config clears every forward, and the first value that ssh reads wins.
            .args(["-o", "ControlPath=none", "-o", "ClearAllForwardings=no"])
            .args(["-o", "ExitOnForwardFailure=yes"])
            .args(["-L", &format!("127.0.0.1:{here}:127.0.0.1:{there}"), NAME])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Away from the terminal, whose Ctrl+C is for anyrig.
            .process_group(0)
            .kill_on_drop(true);
        let child = command.spawn().map_err(|e| not_started(SSH, &e))?;
        let mut door = Door { child, here };
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, here));
        let most = tokio::time::Instant::now() + access.limits.connect;
        while door.is_open() && tokio::time::Instant::now() < most {
            if TcpStream::connect(at).await.is_ok() && door.is_open() {
                return Ok(door);
            }
            sleep(LOOK).await;
        }
        door.close().await;
        Err(access.why(&access.said(LOG)))
    }
}
