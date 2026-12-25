//! The money of every server and every kept thing at one moment.

use std::collections::BTreeMap;

use anyrig_config::Config;
use anyrig_store::{Damaged, Records};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    record::{Body, Record, Reservation, Statement},
    server::Server,
};
use jiff::{Timestamp, tz::TimeZone};

use crate::{Hidden, cost::Cost, kept::KeptMoney, month_start};

/// What one server costs, and what is set aside for it.
#[derive(Clone, Copy, Debug)]
pub struct Money<'a> {
    pub record: &'a Record,
    pub server: &'a Server,
    pub reservation: Option<&'a Reservation>,
    /// The account's name in the config, and nothing when it stands there no more.
    pub account: Option<&'a str>,
    /// At the price of its start. Nothing when it cannot be told.
    pub cost: Option<Cost>,
    /// The most that it can have cost, which is what a limit goes by.
    pub counted: Option<Cost>,
    /// What is set aside for it and not spent yet. Nothing for a server that is gone. Nothing for an open
    /// one means that it cannot be told.
    pub still_reserved: Option<Usd>,
}

impl<'a> Money<'a> {
    fn of(
        record: &'a Record,
        server: &'a Server,
        reservation: Option<&'a Reservation>,
        said: Option<Usd>,
        config: &'a Config,
        now: Timestamp,
    ) -> Self {
        let cost = Cost::of(record, server, reservation, said, now);
        let account = &record.account;
        let named = config.account_of(&account.provider, &account.profile);
        let mut money = Self {
            record,
            server,
            reservation,
            account: named.map(|(name, _)| name),
            cost,
            counted: cost.and_then(|cost| cost.counted(server)),
            still_reserved: None,
        };
        if record.is_open() {
            money.still_reserved = money.most().map(|most| most.less(money.spent()));
        }
        money
    }

    /// The most that it can cost. The reservation was made before its copies, so what those cost beyond it comes on top.
    pub fn most(&self) -> Option<Usd> {
        let beyond = self.server.beside.copied_beyond();
        let amount = self.reservation?.amount;
        Some(
            amount
                .checked_add(beyond)
                .unwrap_or(Usd::from_micros(u64::MAX)),
        )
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
    /// The past servers and kept things whose own records do not say what they did cost.
    pub hidden: Vec<Hidden<'a>>,
    /// Every bucket, snapshot and image, open and gone.
    pub kept: Vec<KeptMoney<'a>>,
    pub(crate) damaged: &'a [Damaged],
    pub(crate) lost: &'a [RecordId],
    pub(crate) lost_kept: &'a [RecordId],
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
        let statements = statements(&records.sound);
        let servers: Vec<_> = records
            .sound
            .iter()
            .filter_map(|record| {
                let reservation = reservations.get(&record.id).copied();
                let server = record.server()?;
                let said = statements.get(record.id.as_str());
                let said = said.and_then(|(_, its)| its.amount());
                Some(Money::of(record, server, reservation, said, config, now))
            })
            .collect();
        let broken = records.damaged.iter();
        let broken = broken.filter_map(|one| Hidden::by_record(one, &reservations, config));
        let mut hidden: Vec<_> = servers.iter().filter_map(Hidden::by_server).collect();
        hidden.extend(broken);
        for one in &mut hidden {
            one.said = statements.get(one.id).map(|(record, _)| *record);
        }
        let kept = records.sound.iter().map(|record| {
            let sizes = records.sizes.get(&record.id).map_or(&[][..], Vec::as_slice);
            let sent = records.sent.get(&record.id).map_or(&[][..], Vec::as_slice);
            KeptMoney::of(record, (sizes, sent), config, now, zone)
        });
        Ok(Self {
            servers,
            hidden,
            kept: kept
                .filter_map(Result::transpose)
                .collect::<Result<_, _>>()?,
            damaged: &records.damaged,
            lost,
            lost_kept: &[],
            config,
            now,
            month: month_start(now, zone)?,
        })
    }

    /// The same, and it knows of the buckets, snapshots and images that have a proof in the home and no record.
    /// Each of them hides a cost, as a lost server does.
    #[must_use]
    pub fn and_lost_kept(mut self, lost: &'a [RecordId]) -> Self {
        self.lost_kept = lost;
        self
    }

    /// Whether a server that cost something since `from` may be missing here, because its record cannot be read or
    /// is lost. It may be one of any account.
    pub fn may_miss_a_server(&self, from: Timestamp) -> bool {
        let mut open = self.damaged.iter().filter(|one| one.open);
        let mut hidden = self.hidden.iter().filter(|one| !one.is_kept);
        !self.lost.is_empty()
            || open.any(Damaged::may_be_a_server)
            || hidden.any(|one| one.may_count(from))
    }

    /// The same for a bucket, a snapshot or an image.
    pub fn may_miss_kept(&self, from: Timestamp) -> bool {
        let mut hidden = self.hidden.iter().filter(|one| one.is_kept);
        self.may_miss_open_kept() || hidden.any(|one| one.may_count(from))
    }

    /// Whether one of them may bill now and cannot be read here.
    pub fn may_miss_open_kept(&self) -> bool {
        let mut open = self.damaged.iter().filter(|one| one.open);
        !self.lost_kept.is_empty() || open.any(Damaged::is_kept)
    }

    /// Whether this computer made the server or the kept thing with this ID and cannot read its record.
    pub fn is_unread(&self, id: &RecordId) -> bool {
        self.lost.contains(id)
            || self.lost_kept.contains(id)
            || self.damaged.iter().any(|one| one.id == id.as_str())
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

/// What people said about the cost of past servers, by the ID of the record that hides it.
fn statements(records: &[Record]) -> BTreeMap<&str, (&Record, &Statement)> {
    records
        .iter()
        .filter_map(|record| match &record.body {
            Body::Statement(its) if its.amount().is_some() => {
                Some((its.of.as_str(), (record, its)))
            }
            _ => None,
        })
        .collect()
}
