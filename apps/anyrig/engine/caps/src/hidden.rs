//! Past servers, buckets, snapshots and images whose own records do not say what they did cost, and what a person
//! said about it.
//!
//! Without a word from a person no cap can be told as long as the time of such a one counts. With one, the
//! caps count what was said, and rather in too many of them than in too few.

use std::collections::BTreeMap;

use anyrig_config::Config;
use anyrig_store::Damaged;
use anyrig_types::{
    id::RecordId,
    money::Usd,
    record::{Body, Record, Reservation, Statement},
    server::{Account, ServerState},
};
use jiff::Timestamp;

use crate::{Book, Cost, Money, cost_of};

/// A closed record that hides what its server or its kept thing did cost.
#[derive(Clone, Debug)]
pub struct Hidden<'a> {
    /// As it stands in the database, where it may be damaged too.
    pub id: &'a str,
    pub account: &'a Account,
    /// The account's name in the config, and nothing when none fits.
    pub named: Option<&'a str>,
    pub provider_id: Option<&'a str>,
    /// Whether it was a bucket, a snapshot or an image.
    pub is_kept: bool,
    /// The latest moment that it can have cost something. The end of time when nobody knows.
    pub until: Timestamp,
    /// It never did cost less, as far as other records say.
    pub least: Usd,
    /// A newer anyrig wrote it, so nothing is lost and an update can read it.
    pub is_newer: bool,
    pub why: &'a str,
    /// The record of what a person said about it.
    pub said: Option<&'a Record>,
    /// Its server can be read, and only its cost is missing.
    is_sound: bool,
}

/// What a person said that the server or the kept thing of a damaged record did cost.
#[derive(Clone, Copy, Debug)]
pub struct Stated<'a> {
    /// The account's name in the config. Without one it counts in every account's caps, because it may belong
    /// to any.
    pub account: Option<&'a str>,
    pub at: &'a Account,
    /// Whether it was a bucket, a snapshot or an image.
    pub is_kept: bool,
    pub cost: Cost,
}

impl<'a> Hidden<'a> {
    /// A damaged row. That of a reservation hides nothing by itself: the record of its server was written in the
    /// same change, and without the reservation that one says that its cost is missing.
    pub(crate) fn by_record(
        one: &'a Damaged,
        reservations: &BTreeMap<&RecordId, &Reservation>,
        config: &'a Config,
    ) -> Option<Self> {
        if one.open || !(one.may_be_a_server() || one.is_kept()) {
            return None;
        }
        let spent = one.id.parse().ok();
        let spent = spent.and_then(|id: RecordId| reservations.get(&id)?.spent);
        let named = config.account_of(&one.account.provider, &one.account.profile);
        Some(Self {
            id: &one.id,
            account: &one.account,
            named: named.map(|(name, _)| name),
            provider_id: one.provider_id.as_deref(),
            is_kept: one.is_kept(),
            until: one.changed_at,
            least: spent.unwrap_or_default(),
            is_newer: one.is_newer,
            why: &one.why,
            said: None,
            is_sound: false,
        })
    }

    /// A server that can be read, without the reservation in which its cost was written down.
    pub(crate) fn by_server(money: &Money<'a>) -> Option<Self> {
        let (record, server) = (money.record, money.server);
        let spent = money.reservation.and_then(|its| its.spent);
        if server.state != ServerState::Gone || spent.is_some() {
            return None;
        }
        let until = server.gone_at.unwrap_or(record.changed_at);
        let least = |from| cost_of(server.price_per_hour, from, until).ok();
        Some(Self {
            id: record.id.as_str(),
            account: &record.account,
            named: money.account,
            provider_id: server.provider_id.as_deref(),
            is_kept: false,
            until,
            least: server.started_at.and_then(least).unwrap_or_default(),
            is_newer: false,
            why: "the record of its cost is missing",
            said: None,
            is_sound: true,
        })
    }

    /// What was said about it.
    pub fn statement(&self) -> Option<&'a Statement> {
        match &self.said?.body {
            Body::Statement(its) => Some(its),
            _ => None,
        }
    }

    /// Whether nobody can tell what it did cost since `from`.
    pub fn is_unknown(&self, from: Timestamp) -> bool {
        self.said.is_none() && self.until >= from
    }

    /// The same for a damaged one, which may belong to anybody. A sound one is found among the servers.
    pub(crate) fn may_count(&self, from: Timestamp) -> bool {
        !self.is_sound && self.is_unknown(from)
    }
}

impl<'a> Book<'a> {
    /// What people said about damaged records. What they said about a sound one is that server's own cost.
    pub fn stated(&self) -> impl Iterator<Item = Stated<'a>> {
        let damaged = self.hidden.iter().filter(|one| !one.is_sound);
        damaged.filter_map(|one| {
            let its = one.statement()?;
            Some(Stated {
                account: one.named,
                at: one.account,
                is_kept: one.is_kept,
                cost: Cost::at(its.until, its.amount()?),
            })
        })
    }
}
