//! The way from this computer to a model, for as long as one program holds it.

use std::{
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use anyrig_access::{Forward, Host, Ports, free_port};
use anyrig_actions::Engine;
use anyrig_base::{lock::Lock, stop::Asked};
use anyrig_types::cause::{Cause, Refusal};

use crate::model::Model;

/// The longest pause between two tries to open a way that broke.
const LONGEST: u64 = 60;
/// A port of this computer answers at once or not at all.
const AT_ONCE: Duration = Duration::from_millis(200);

/// The way to one model that this program holds between two looks. Dropping it closes it.
#[derive(Default)]
pub struct Door {
    forward: Option<Forward>,
    /// Only one program holds the way to a model, so its port here stays the same.
    lock: Option<Lock>,
    tries: u32,
    next: Option<Instant>,
}

impl Door {
    /// The port here that leads to the model. It opens the way when nobody holds it, and gives the port of the
    /// one that another program holds.
    pub(super) async fn open(
        &mut self,
        engine: &Engine,
        host: &Host<'_>,
        model: &mut Model,
        asked: &Asked,
    ) -> Result<u16, Refusal> {
        if self.lock.is_none() {
            self.lock = Lock::try_take(&engine.home.lock(&format!("door-{}", model.id)))?;
        }
        if self.lock.is_none() {
            let here = model.here.filter(|port| answers(*port));
            return here.ok_or_else(|| closed("another program is just opening it"));
        }
        if let Some(forward) = &mut self.forward
            && forward.is_open()
        {
            return Ok(forward.here);
        }
        self.forward = None;
        if self.next.is_some_and(|next| next > Instant::now()) {
            return Err(closed("it broke, and it is opened again in a moment"));
        }
        let ports = Ports {
            there: model.port,
            here: model.here.unwrap_or(0),
        };
        let mut opened = host.forward(ports, asked).await;
        let is_taken = ports.here != 0 && free_port(ports.here).is_err();
        if opened.is_err() && is_taken && !model.is_here_chosen {
            // Something else has that port by now, and nobody asked for this very one. After any other fault it is
            // tried again, because programs know the address.
            opened = host.forward(Ports { here: 0, ..ports }, asked).await;
        }
        match opened {
            Ok(forward) => {
                let here = forward.here;
                model.here = Some(here);
                (self.forward, self.tries, self.next) = (Some(forward), 0, None);
                Ok(here)
            }
            Err(why) => {
                let pause = 2_u64.saturating_pow(self.tries).min(LONGEST);
                self.tries += 1;
                self.next = Some(Instant::now() + Duration::from_secs(pause));
                Err(closed(&why.message))
            }
        }
    }
}

fn closed(why: &str) -> Refusal {
    Refusal::new(
        Cause::CannotTell,
        format!(
            "The way to the model is closed: {}",
            why.trim_end_matches('.')
        ),
        "Nothing is wrong with the model for that. Hold the way open: anyrig models open",
    )
}

/// Whether something listens on this port of this computer.
pub(super) fn answers(port: u16) -> bool {
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    TcpStream::connect_timeout(&at, AT_ONCE).is_ok()
}
