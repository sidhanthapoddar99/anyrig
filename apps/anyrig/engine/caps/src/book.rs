//! The money of every server at one moment.

use std::collections::BTreeMap;

use anyrig_config::Config;
use anyrig_store::{Damaged, Records};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    record::{Body, Record, Reservation},
    server::Server,
};
use jiff::{Timestamp, tz::TimeZone};

use crate::{cost::Cost, may_count, month_start};

/// What one server costs, and what is set aside for it.
#[derive(Clone, Copy, Debug)]
pub struct Money<'a> {
    pub record: &'a Record,
    pub server: &'a Server,
    pub reservation: Option<&'a Reservation>,
    /// The account's name in the config, and nothing when it stands there no more.
    pub account: Option<&'a str>,
    /// Nothing when it cannot be told.
    pub cost: Option<Cost>,
    /// What is set aside for it and not spent yet. Nothing for a server that is gone. Nothing for an open
    /// one means that it cannot be told.
    pub still_reserved: Option<Usd>,
}

impl<'a> Money<'a> {
    fn of(
        record: &'a Record,
        server: &'a Server,
        reservation: Option<&'a Reservation>,
        config: &'a Config,
        now: Timestamp,
    ) -> Self {
        let cost = Cost::of(record, server, reservation, now);
        let account = &record.account;
        let named = config.account_of(&account.provider, &account.profile);
        let mut money = Self {
            record,
            server,
            reservation,
            account: named.map(|(name, _)| name),
            cost,
            still_reserved: None,
        };
        if record.is_open() {
            money.still_reserved = reservation.map(|its| its.amount.less(money.spent()));
        }
        money
    }

    fn spent(&self) -> Usd {
        self.cost.map_or(Usd::ZERO, |cost| cost.amount)
    }

    /// How much more of a cap this server takes once `amount` is set aside for it.
    pub fn adds(&self, amount: Usd) -> Usd {
        amount
            .less(self.spent())
            .less(self.still_reserved.unwrap_or_default())
    }
}

/// The money of every server, worked out from all records, open and closed.
#[derive(Clone, Debug)]
pub struct Book<'a> {
    pub servers: Vec<Money<'a>>,
    pub(crate) damaged: &'a [Damaged],
    pub(crate) lost: &'a [RecordId],
    pub(crate) config: &'a Config,
    pub(crate) now: Timestamp,
    pub(crate) month: Timestamp,
}

impl<'a> Book<'a> {
    /// `records` holds the closed ones too, because what they cost still counts. `lost` are the servers that
    /// have a proof in the home and no record, as after the database was lost. `zone` says when a month
    /// begins.
    pub fn open(
        records: &'a Records,
        lost: &'a [RecordId],
        config: &'a Config,
        now: Timestamp,
        zone: &TimeZone,
    ) -> Result<Self, Refusal> {
        let reservations = reservations(&records.sound);
        let servers = records
            .sound
            .iter()
            .filter_map(|record| {
                let reservation = reservations.get(&record.id).copied();
                let server = record.server()?;
                Some(Money::of(record, server, reservation, config, now))
            })
            .collect();
        Ok(Self {
            servers,
            damaged: &records.damaged,
            lost,
            config,
            now,
            month: month_start(now, zone)?,
        })
    }

    /// Whether a server that cost something since `from` may be missing here, because its record cannot be read or
    /// is lost. It may be one of any account.
    pub fn may_miss_a_server(&self, from: Timestamp) -> bool {
        !self.lost.is_empty() || self.damaged.iter().any(|one| may_count(one, from))
    }

    /// Whether this computer started the server with this ID and cannot read its record.
    pub fn is_unread(&self, id: &RecordId) -> bool {
        self.lost.contains(id) || self.damaged.iter().any(|one| one.id == id.as_str())
    }

    /// The same by the provider's own ID, where the row still says it.
    pub fn is_unread_at_provider(&self, provider_id: &str) -> bool {
        let mut damaged = self.damaged.iter();
        damaged.any(|one| one.provider_id.as_deref() == Some(provider_id))
    }

    pub fn server(&self, id: &RecordId) -> Option<&Money<'a>> {
        self.servers.iter().find(|one| one.record.id == *id)
    }
}

/// The reservation of each server, by the server's record.
fn reservations(records: &[Record]) -> BTreeMap<&RecordId, &Reservation> {
    records
        .iter()
        .filter_map(|record| match &record.body {
            Body::Reservation(reservation) => Some((&reservation.server, reservation)),
            _ => None,
        })
        .collect()
}
