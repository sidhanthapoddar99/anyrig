//! One limit over servers that belong together: the members of a fleet, or the servers of a pool.
//!
//! It is asked beside the caps of the person and never in their place. It counts by the request key that each
//! server was started with, because that stands in the server's own record from before the provider is asked.

use anyrig_store::{Records, Shared};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    record::Record,
};

use crate::{
    Book,
    taken::{DAY, has_keys},
};

/// What such servers did cost and what is still set aside for them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sum {
    pub used: Usd,
    pub reserved: Usd,
    /// Some part of it cannot be told, so the true number may be higher.
    pub is_unsure: bool,
}

impl Sum {
    /// All that counts against the limit.
    pub fn all(&self) -> Usd {
        let all = self.used.checked_add(self.reserved);
        all.unwrap_or(Usd::from_micros(u64::MAX))
    }
}

impl Book<'_> {
    /// What the servers under this limit take of it, by the sum that every cap goes by.
    pub fn sum_of(&self, shared: &Shared) -> Result<Sum, Refusal> {
        let tally = self.tally_of(&shared.keys, shared.since)?;
        Ok(Sum {
            used: tally.used,
            reserved: tally.reserved,
            is_unsure: tally.doubt.is_some(),
        })
    }

    /// Refuses when `adds` more would pass the limit, or when nobody can tell what is left of it. A record that
    /// cannot be read may be one of these servers, so then nobody can.
    pub fn check_shared(&self, shared: &Shared, adds: Usd) -> Result<(), Refusal> {
        let tally = self.tally_of(&shared.keys, shared.since)?;
        let whose = &shared.whose;
        if let Some(doubt) = tally.doubt {
            return Err(Refusal::new(
                doubt.cause,
                format!(
                    "Nobody can tell what is left of the limit of {whose}: {}",
                    doubt.why
                ),
                doubt.fix,
            ));
        }
        let left = shared.most.less(tally.used).less(tally.reserved);
        if adds <= left {
            return Ok(());
        }
        let span = shared.since.map_or(" for the last 24 hours", |_| "");
        Err(Refusal::new(
            Cause::CapReached,
            format!(
                "It could cost {adds}, and {left} is left of the {} for {whose}{span}: {} is spent and {} is \
                 set aside",
                shared.most, tally.used, tally.reserved
            ),
            "Wait until something of it is given back, or start with a higher limit",
        ))
    }

    /// Refuses to give a running server to a project whose own cap has no room for it, or whose hours are
    /// shorter than the time that the server has left. The caps of the person count the server already, and
    /// only the project's does not yet.
    pub fn check_for_project(&self, server: &Record, project: Option<&str>) -> Result<(), Refusal> {
        let (Some(its), Some(money)) = (self.config.project_of(project), self.server(&server.id))
        else {
            return Ok(());
        };
        if server.project.as_deref() == project {
            return Ok(());
        }
        if let (Some(_), Some(end)) = (its.hours, money.server.proved_end) {
            let as_its = Record {
                project: project.map(ToOwned::to_owned),
                ..server.clone()
            };
            self.check_end(&as_its, end).map_err(|why| {
                let fix = "Start a server without the pool, or raise caps.hours there";
                Refusal::new(why.cause, why.message, fix)
            })?;
        }
        if its.day.is_none() {
            return Ok(());
        }
        let used = money.counted.map(|cost| cost.after(self.now - DAY));
        let adds = used
            .zip(money.still_reserved)
            .and_then(|(used, reserved)| used.checked_add(reserved));
        let rows = self.taken()?;
        let left = rows
            .iter()
            .find(|row| row.project.as_deref() == project)
            .and_then(crate::Taken::left);
        match (adds, left) {
            (Some(adds), Some(left)) if adds <= left => Ok(()),
            (Some(adds), Some(left)) => Err(Refusal::new(
                Cause::CapReached,
                format!(
                    "The server counts for {adds}, and {left} is left of the cap of project {} for the last \
                     24 hours",
                    its.name
                ),
                format!(
                    "End a server of the project, or raise caps.day in {}",
                    its.file
                ),
            )),
            _ => Err(Refusal::new(
                Cause::CannotTell,
                format!(
                    "Nobody can tell what is left of the cap of project {}",
                    its.name
                ),
                "See which record is wrong: anyrig status",
            )),
        }
    }
}

/// The servers whose request key begins so, oldest first.
pub fn with_keys(records: &Records, keys: String) -> impl Iterator<Item = &Record> {
    records
        .sound
        .iter()
        .filter(move |record| has_keys(record, &keys))
}
