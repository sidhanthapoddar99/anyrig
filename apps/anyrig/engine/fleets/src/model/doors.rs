//! The ways from this computer to the models, for as long as one program holds them.

use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use anyrig_access::{Door, Host};
use anyrig_actions::Engine;
use anyrig_base::lock::Lock;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

use crate::model::Model;

/// The longest pause between two tries to open a way that broke.
const LONGEST: u64 = 60;
/// A port of this computer answers at once or not at all.
const AT_ONCE: Duration = Duration::from_millis(200);

/// The ways that this program holds. Dropping it closes all of them.
#[derive(Debug, Default)]
pub struct Doors {
    all: BTreeMap<RecordId, Held>,
}

#[derive(Debug)]
struct Held {
    door: Option<Door>,
    /// Only one program holds the way to a model, so its port here stays the same.
    _lock: Lock,
    tries: u32,
    next: Instant,
}

impl Doors {
    /// The port here that leads to the model. It opens the way when nobody holds it, and gives the port of the
    /// one that another program holds.
    pub(super) async fn open(
        &mut self,
        engine: &Engine,
        host: &Host<'_>,
        model: &mut Model,
    ) -> Result<u16, Refusal> {
        if !self.all.contains_key(&model.id) {
            let Some(lock) = Lock::try_take(&engine.home.lock(&format!("door-{}", model.id)))?
            else {
                return model
                    .here
                    .filter(|port| answers(*port))
                    .ok_or_else(|| closed("another program is just opening it"));
            };
            let held = Held {
                door: None,
                _lock: lock,
                tries: 0,
                next: Instant::now(),
            };
            self.all.insert(model.id.clone(), held);
        }
        let Some(held) = self.all.get_mut(&model.id) else {
            return Err(Refusal::internal("A door that was just made is gone"));
        };
        if let Some(door) = &mut held.door
            && door.is_open()
        {
            return Ok(door.here);
        }
        held.door = None;
        if held.next > Instant::now() {
            return Err(closed("it broke, and it is opened again in a moment"));
        }
        match host.door(model.here, model.port).await {
            Ok(door) => {
                let here = door.here;
                model.here = Some(here);
                (held.door, held.tries) = (Some(door), 0);
                Ok(here)
            }
            Err(why) => {
                let pause = 2_u64.saturating_pow(held.tries).min(LONGEST);
                held.tries += 1;
                held.next = Instant::now() + Duration::from_secs(pause);
                Err(closed(&why.message))
            }
        }
    }

    pub(super) async fn close(&mut self, model: &RecordId) {
        if let Some(Held {
            door: Some(door), ..
        }) = self.all.remove(model)
        {
            door.close().await;
        }
    }

    /// Closes the ways to every other model, such as one that another program has ended meanwhile.
    pub(crate) async fn keep_only(&mut self, open: &[&RecordId]) {
        let others: Vec<_> = self
            .all
            .keys()
            .filter(|id| !open.contains(id))
            .cloned()
            .collect();
        for id in others {
            self.close(&id).await;
        }
    }

    /// Closes all of them and waits until no `ssh` of them is left.
    pub async fn close_all(self) {
        for held in self.all.into_values() {
            if let Some(door) = held.door {
                door.close().await;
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
