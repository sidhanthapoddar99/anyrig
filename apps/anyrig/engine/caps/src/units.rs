//! How much of a cap in units is taken, such as compute units in a month. It counts beside the caps in
//! dollars and never in place of them: units from a subscription are paid already, and a person may want to
//! spread them over the month.

use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    server::ServerState,
    units::number,
};
use jiff::{SignedDuration, Timestamp};

use crate::{Book, Money, cost::LEAST};

/// How much of one account's units is taken this month.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitsTaken {
    /// The account's name in the config.
    pub account: String,
    /// The word that its offers have for them. Nothing while no server of the account has shown one.
    pub unit: Option<String>,
    /// In thousandths, as everything here. Nothing when none is set.
    pub cap: Option<u64>,
    pub used: u64,
    /// Set aside for the open servers and not used yet, also what falls after the month.
    pub reserved: u64,
    /// Whether a server hides what it used. The two sums are then the least it can be.
    pub at_least: bool,
}

impl UnitsTaken {
    /// What may still be set aside. Nothing without a cap, and nothing when it cannot be told.
    pub fn left(&self) -> Option<u64> {
        let left = |cap: u64| cap.saturating_sub(self.used).saturating_sub(self.reserved);
        self.cap.filter(|_| !self.at_least).map(left)
    }
}

/// What a server costs from its start to its reserved end, in thousandths of its unit.
fn whole(record: &Record) -> Option<u64> {
    let server = record.server()?;
    let from = server.started_at.unwrap_or(record.created_at);
    let time = server.reserved_end.duration_since(from).max(LEAST);
    server.own_price.as_deref()?.for_time(time)
}

impl Money<'_> {
    /// What it used from `from` on. Nothing when that cannot be told.
    pub fn units_since(&self, from: Timestamp) -> Option<u64> {
        let own = self.server.own_price.as_deref()?;
        let cost = self.cost?;
        if self.server.started_at.is_none() {
            // Nothing runs yet, or nothing ever did. What is set aside for it counts whole meanwhile.
            return Some(0);
        }
        let all = cost.seconds_between(Timestamp::MIN, Timestamp::MAX);
        let least = u64::try_from(LEAST.as_secs()).unwrap_or(0);
        let mut seconds = cost.seconds_between(from, Timestamp::MAX);
        // An hour at least, as in dollars. It counts in the month in which the server ended.
        if all < least && (seconds > 0 || all == 0) {
            seconds += least - all;
        }
        own.for_time(SignedDuration::from_secs(i64::try_from(seconds).ok()?))
    }

    /// What is set aside for it and not used yet. Nothing when that cannot be told.
    fn units_reserved(&self) -> Option<u64> {
        if self.server.state == ServerState::Gone {
            return Some(0);
        }
        let used = self.units_since(Timestamp::MIN)?;
        Some(whole(self.record)?.saturating_sub(used))
    }
}

impl Book<'_> {
    /// One row for each account that has a cap in units or a server that was paid in units, in the order of the
    /// config.
    pub fn units_taken(&self) -> Vec<UnitsTaken> {
        let accounts = self.config.accounts.iter();
        accounts
            .map(|(name, its)| self.units_of(name, its.units))
            .filter(|row| row.cap.is_some() || row.unit.is_some())
            .collect()
    }

    fn units_of(&self, name: &str, cap: Option<u32>) -> UnitsTaken {
        let its = || self.servers.iter().filter(|one| one.account == Some(name));
        let mut row = UnitsTaken {
            account: name.to_owned(),
            unit: None,
            cap: cap.map(|cap| u64::from(cap) * 1000),
            used: 0,
            reserved: 0,
            // A record that nobody can read may be a server of any account.
            at_least: !self.lost.is_empty()
                || self
                    .damaged
                    .iter()
                    .any(|one| one.open && one.may_be_a_server())
                || self.hidden.iter().any(|one| one.may_count(self.month)),
        };
        for one in its() {
            let Some(own) = &one.server.own_price else {
                // A server without a price in units hides what it uses, as long as it can use any this month.
                let is_past = one.server.gone_at.is_some_and(|gone| gone < self.month);
                row.at_least |= !is_past && one.server.started_at.is_some();
                continue;
            };
            row.unit.get_or_insert_with(|| own.unit.clone());
            let (used, reserved) = (one.units_since(self.month), one.units_reserved());
            row.at_least |= used.is_none() || reserved.is_none();
            row.used = row.used.saturating_add(used.unwrap_or_default());
            row.reserved = row.reserved.saturating_add(reserved.unwrap_or_default());
        }
        row
    }

    /// Refuses a server that could pass the account's cap in units until its reserved end, and one whose units
    /// nobody can tell. An extension adds only what is not set aside for it yet.
    pub(crate) fn check_units(&self, name: &str, record: &Record) -> Result<(), Refusal> {
        let cap = self.config.accounts.get(name).and_then(|its| its.units);
        if cap.is_none() {
            return Ok(());
        }
        let key = format!("accounts.{name}.units");
        let row = self.units_of(name, cap);
        let own = record
            .server()
            .and_then(|server| server.own_price.as_deref());
        let Some((own, all)) = own.zip(whole(record)) else {
            return Err(Refusal::new(
                Cause::CannotTell,
                format!(
                    "{key} in config.toml caps units, and the provider does not say how many this server uses"
                ),
                format!("Take {key} out of config.toml, and set a cap in dollars"),
            ));
        };
        let Some(left) = row.left() else {
            return Err(Refusal::new(
                Cause::CannotTell,
                format!(
                    "Nobody can tell what is left of {key} in config.toml, because a server hides what it used"
                ),
                "See what is wrong: anyrig status",
            ));
        };
        let before = self.server(&record.id).and_then(|one| {
            let used = one.units_since(Timestamp::MIN)?;
            used.checked_add(one.units_reserved()?)
        });
        let adds = all.saturating_sub(before.unwrap_or_default());
        if adds <= left {
            return Ok(());
        }
        let unit = &own.unit;
        Err(Refusal::new(
            Cause::CapReached,
            format!(
                "It could use {} {unit}, and {} is left of the {} {unit} that {key} allows this month: {} is \
                 used and {} is set aside for servers that still run",
                number(adds),
                number(left),
                number(row.cap.unwrap_or_default()),
                number(row.used),
                number(row.reserved),
            ),
            format!(
                "Ask for a shorter time or a type that uses less, end a server you no longer need, or raise \
                 {key} in config.toml"
            ),
        ))
    }
}
