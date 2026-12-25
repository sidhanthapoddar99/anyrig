//! What a start may get of what the account pays for already.

use std::time::Duration;

use anyrig_lifecycle::Lifecycle;
use anyrig_provider_contract::Reservation;
use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    server::{Capacity, Server},
};
use jiff::Timestamp;

use super::{Cover, Covered, Told, covers, of};
use crate::{beforehand::asked_for, share::Heard, whose::Place};

/// How long a start waits for it. Without an answer it only knows less.
const FOR_A_START: Duration = Duration::from_secs(15);

/// What one login has paid for in one region, and the servers of this computer that the provider may not have counted
/// there.
#[derive(Debug, Default)]
pub(crate) struct Paid {
    told: Vec<Reservation>,
    started: Vec<Server>,
    region: String,
    now: Timestamp,
    /// Why it is an old answer.
    pub(crate) old: Option<String>,
}

impl Paid {
    /// `None` where the provider gives no answer or has no such thing, because a start goes on without it.
    pub(crate) fn of(
        life: &Lifecycle<'_>,
        place: &Place<'_>,
        capacity: Capacity,
    ) -> Result<Option<Self>, Refusal> {
        if capacity == Capacity::Spot {
            // A spot server gets no reservation and no discount, so nobody has to be asked.
            return Ok(Some(Self::default()));
        }
        let Ok(Some(heard)) = of(place, FOR_A_START) else {
            return Ok(None);
        };
        Self::heard(life.store, place, heard).map(Some)
    }

    /// What this answer comes to, together with what this computer started since.
    pub(crate) fn heard(
        store: &Store,
        place: &Place<'_>,
        heard: Heard<Told>,
    ) -> Result<Self, Refusal> {
        let at = heard.answer.at;
        // One that was asked for before the provider answered may have been made after it.
        let started = asked_for(store, place, |record, server| {
            server.capacity == Capacity::OnDemand
                && (record.created_at > at || server.started_at.is_none_or(|since| since > at))
        })?;
        Ok(Self {
            told: heard.answer.reservations,
            started,
            region: place.region.to_owned(),
            now: place.clock.now(),
            old: heard.old,
        })
    }

    /// Whether so many servers of this type would get some of it, and of which one.
    pub(crate) fn covers(&self, server_type: &str, count: u32) -> Cover<'_> {
        let its = self.started.iter();
        let its = its.filter(|server| server.server_type == server_type);
        let started = u32::try_from(its.count()).unwrap_or(u32::MAX);
        let what = (server_type, count);
        let its = covers(&self.told, what, &self.region, started, self.now);
        if self.old.is_none() {
            return its;
        }
        Cover {
            // Since then others may have taken what was free, and there may be something new.
            covered: match its.by {
                Some(_) => Covered::Maybe,
                None => Covered::NotKnown,
            },
            ..its
        }
    }
}

#[cfg(test)]
mod tests {
    use anyrig_provider_contract::Gets;

    use super::*;

    /// Others may have taken the free place since then, so nothing old makes a start dearer than it has to be.
    #[test]
    fn an_old_answer_is_never_certain() {
        let place = Reservation {
            id: "r-1".to_owned(),
            kind: "capacity reservation".to_owned(),
            region: None,
            server_type: Some("big".to_owned()),
            count: Some(1),
            used: Some(0),
            ends: None,
            price_per_hour: None,
            holds_machines: true,
            gets: Gets::Surely,
        };
        let covered = |old: Option<&str>, server_type| {
            let paid = Paid {
                told: vec![place.clone()],
                old: old.map(str::to_owned),
                ..Paid::default()
            };
            paid.covers(server_type, 1).covered
        };
        let old = Some("This is from 8h 00m ago");
        assert_eq!(covered(None, "big"), Covered::Yes);
        assert_eq!(covered(old, "big"), Covered::Maybe);
        assert_eq!(covered(None, "small"), Covered::No);
        assert_eq!(covered(old, "small"), Covered::NotKnown);
    }
}
