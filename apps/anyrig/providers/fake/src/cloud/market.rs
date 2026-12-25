//! The fake cloud as a market of strangers' machines. Each server is a container that ends itself by a call from
//! inside, and a stopped one bills on.

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::money::Usd;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::Cloud;
use crate::types;

/// What a test wants such a market to be like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Market {
    /// Each type is one machine, which is off the list once it is rented.
    pub sells_once: bool,
    /// When the owners take their machines back.
    pub until: Option<Timestamp>,
    /// It gives everything for every region that it is asked for.
    pub has_no_regions: bool,
}

impl Cloud {
    /// Whether somebody has this type already, where there is only one of each.
    pub(crate) fn is_taken(&self, server_type: &str) -> bool {
        let sells_once = self.market.is_some_and(|market| market.sells_once);
        sells_once && self.has_type(server_type)
    }

    /// Whether this server runs and its call from inside would be taken.
    pub(crate) fn can_call(&self, id: &str) -> bool {
        self.door_of(id)
            .is_some_and(|door| door.inside().can_call())
    }

    /// Nothing is wrong when the server lasts until this end, for no more than this in an hour.
    pub(crate) fn lasts(&self, id: &str, end: Timestamp, most: Usd) -> Result<(), Failure> {
        let Some(market) = self.market else {
            return Ok(());
        };
        let times = if self.is_dearer { 2 } else { 1 };
        let price = types::price(&self.type_of(id).unwrap_or_default()).micros() * times;
        let refuse = |why: &str| {
            Err(Failure::new(
                FailureKind::NoCapacity,
                format!("fake: {why}"),
            ))
        };
        if price > most.micros() {
            return refuse("it costs more than was agreed to");
        }
        if market.until.is_some_and(|until| until <= end) {
            return refuse("its owner takes the machine back before that end");
        }
        Ok(())
    }

    fn type_of(&self, id: &str) -> Option<String> {
        let server = self.visible().find(|s| s.id == id)?;
        Some(server.server_type.clone())
    }

    fn has_type(&self, server_type: &str) -> bool {
        self.visible().any(|s| s.server_type == server_type)
    }

    /// Writes this end down beside the server, when it is a later one.
    pub(crate) fn note_end(&mut self, id: &str, end: Timestamp) {
        let server = self.running(id).expect("the server runs");
        server.planned_end = server.planned_end.max(Some(end));
    }
}
