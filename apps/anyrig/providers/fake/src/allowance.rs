//! What the fake cloud allows an account: calls in a minute, servers at once, and what it has paid for already.

mod purpose;

use std::time::Duration;

use anyrig_base::budget::{Bucket, Budget};
use anyrig_provider_contract::{Failure, FailureKind, Gets, Quota, Reservation};
use anyrig_types::server::Capacity;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{Fake, NAME, Operation, REGION, cloud::Cloud};

/// Where a person would ask the fake cloud for more. Nobody answers there.
const MORE: &str = "https://fake.invalid/quotas";
/// The login that the budget of its calls is kept for.
const LOGIN: &str = "test";
/// One call, in parts so small that a thousandth of a second always brings whole ones back.
const CALL: i64 = 120_000;

/// Everything that a test limits here. A new cloud limits nothing.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Allowance {
    buckets: Vec<Allowed>,
    /// Another program on the same account always uses half of every bucket.
    is_shared: bool,
    refused: usize,
    /// The longest that a call of each kind waited in anyrig before it was made, in milliseconds.
    waited: Vec<(Operation, u64)>,
    quotas: Vec<(String, u64)>,
    hides_quotas: bool,
    reserved: Vec<Kept>,
    hides_reserved: bool,
}

/// One bucket, as the provider itself counts it. anyrig's own count is another one.
#[derive(Debug, Serialize, Deserialize)]
struct Allowed {
    on: Operation,
    size: u32,
    per_minute: u32,
    /// In parts of a call.
    left: i64,
    at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Kept {
    id: String,
    kind: String,
    server_type: Option<String>,
    count: Option<u32>,
    used: Option<u32>,
    ends: Option<Timestamp>,
    /// Only a server that names it gets a place in it.
    only_named: bool,
}

impl Allowed {
    fn take(&mut self, now: Timestamp, is_shared: bool) -> bool {
        let parts = if is_shared { 1 } else { 2 };
        let passed = now.duration_since(self.at).as_millis().max(0);
        let back = passed * i128::from(self.per_minute) * parts;
        let most = i64::from(self.size) * CALL / if is_shared { 2 } else { 1 };
        let back = i64::try_from(back).unwrap_or(most);
        self.left = self.left.saturating_add(back).min(most);
        self.at = now;
        let is_there = self.left >= CALL;
        if is_there {
            self.left -= CALL;
        }
        is_there
    }
}

impl Allowance {
    /// Takes one call and says whether there was still one left for it.
    pub(crate) fn allows(&mut self, now: Timestamp, on: Operation) -> Result<(), Failure> {
        let is_shared = self.is_shared;
        let bucket = self.buckets.iter_mut().find(|bucket| bucket.on == on);
        if bucket.is_none_or(|bucket| bucket.take(now, is_shared)) {
            return Ok(());
        }
        self.refused += 1;
        Err(Failure::new(
            FailureKind::RateLimited,
            format!("fake: too many requests of the kind {on:?}"),
        ))
    }

    /// Refuses a start of a type whose quota is full.
    pub(crate) fn may_start(&self, server_type: &str, running: u64) -> Result<(), Failure> {
        match self.quota(server_type) {
            Some(most) if running >= most => Err(Failure::new(
                FailureKind::QuotaFull,
                format!("fake: the quota of {most} for {server_type} is full"),
            )),
            _ => Ok(()),
        }
    }

    fn quota(&self, server_type: &str) -> Option<u64> {
        let its = self.quotas.iter().find(|(name, _)| name == server_type);
        its.map(|(_, most)| *most)
    }
}

fn raise<T: Default + Copy>(all: &mut Vec<(Operation, T)>, on: Operation, to: impl Fn(T) -> T) {
    match all.iter_mut().find(|(one, _)| *one == on) {
        Some((_, value)) => *value = to(*value),
        None => all.push((on, to(T::default()))),
    }
}

fn found<T: Default + Copy>(all: &[(Operation, T)], on: Operation) -> T {
    let its = all.iter().find(|(one, _)| *one == on);
    its.map(|(_, value)| *value).unwrap_or_default()
}

impl Fake {
    /// From now on it allows so many of these calls at once, and so many more each minute. More of them are
    /// refused, and anyrig knows the limit as it knows those that a real provider publishes.
    pub fn allow(&self, on: Operation, size: u32, per_minute: u32) {
        self.with(|cloud| {
            let at = cloud.now;
            let buckets = &mut cloud.allowance.buckets;
            buckets.retain(|bucket| bucket.on != on);
            buckets.push(Allowed {
                on,
                size,
                per_minute,
                left: i64::from(size) * CALL,
                at,
            });
        });
    }

    /// From now on another program on the same account always uses half of every bucket, of which anyrig hears
    /// nothing.
    pub fn share_limits(&self) {
        self.with(|cloud| cloud.allowance.is_shared = true);
    }

    /// How many calls it refused because there were too many.
    pub fn refused(&self) -> usize {
        self.with(|cloud| cloud.allowance.refused)
    }

    /// The longest that anyrig held one of these calls back before it made it.
    pub fn longest_wait(&self, on: Operation) -> Duration {
        Duration::from_millis(self.with(|cloud| found(&cloud.allowance.waited, on)))
    }

    /// From now on the account may have so many servers of this type at once.
    pub fn set_quota(&self, server_type: &str, most: u64) {
        self.with(|cloud| {
            let quotas = &mut cloud.allowance.quotas;
            quotas.retain(|(name, _)| name != server_type);
            quotas.push((server_type.to_owned(), most));
        });
    }

    /// From now on the login may not read its quotas.
    pub fn hide_quotas(&self) {
        self.with(|cloud| cloud.allowance.hides_quotas = true);
    }

    /// The account has paid for machines already: a kind, a type, how many, how many of them are in use, and when
    /// that ends. What is `None` here is what the provider does not say.
    pub fn reserve(
        &self,
        kind: &str,
        server_type: Option<&str>,
        (count, used): (Option<u32>, Option<u32>),
        ends: Option<Timestamp>,
    ) {
        self.with(|cloud| {
            let reserved = &mut cloud.allowance.reserved;
            reserved.push(Kept {
                id: format!("reserved-{}", reserved.len() + 1),
                kind: kind.to_owned(),
                server_type: server_type.map(str::to_owned),
                count,
                used,
                ends,
                only_named: false,
            });
        });
    }

    /// From now on every reservation is only for servers that name it, which anyrig never does.
    pub fn name_reservations(&self) {
        self.with(|cloud| {
            let all = &mut cloud.allowance.reserved;
            all.iter_mut().for_each(|kept| kept.only_named = true);
        });
    }

    /// From now on the login may not read what the account has reserved.
    pub fn hide_reservations(&self) {
        self.with(|cloud| cloud.allowance.hides_reserved = true);
    }

    /// Waits as every provider does before a call, by the budget that all programs of this home share. Only a call
    /// with a limit is counted.
    pub(crate) async fn spend(&self, on: Operation) {
        let limit = self.with(|cloud| {
            let mut buckets = cloud.allowance.buckets.iter();
            let bucket = buckets.find(|bucket| bucket.on == on)?;
            Some((bucket.size, bucket.per_minute))
        });
        let Some((size, per_minute)) = limit else {
            return;
        };
        let bucket = Bucket {
            name: on.word(),
            size,
            per_minute,
        };
        let home = self.file.parent().unwrap_or(&self.file);
        let budget = Budget::of(home, NAME, LOGIN);
        let spend = budget.spend(self, REGION, &bucket, 1);
        let waited = anyrig_base::budget::with(on.purpose(), spend).await;
        let waited = u64::try_from(waited.as_millis()).unwrap_or(u64::MAX);
        self.with(|cloud| {
            raise(&mut cloud.allowance.waited, on, |most: u64| {
                most.max(waited)
            })
        });
    }
}

impl Cloud {
    pub(crate) fn quotas(&self) -> Result<Vec<Quota>, Failure> {
        if self.allowance.hides_quotas {
            return Err(Failure::new(
                FailureKind::NotAllowed,
                "fake: the login may not read quotas",
            ));
        }
        let quota = |(server_type, most): &(String, u64)| Quota {
            name: format!("Servers of the type {server_type}"),
            region: REGION.to_owned(),
            capacity: Some(Capacity::OnDemand),
            server_types: vec![server_type.clone()],
            measure: "servers".to_owned(),
            most: *most,
            used: Some(self.running_of(server_type)),
            more: Some(MORE.to_owned()),
        };
        Ok(self.allowance.quotas.iter().map(quota).collect())
    }

    pub(crate) fn reservations(&self) -> Result<Vec<Reservation>, Failure> {
        if self.allowance.hides_reserved {
            return Err(Failure::new(
                FailureKind::NotAllowed,
                "fake: the login may not read reservations",
            ));
        }
        let one = |kept: &Kept| Reservation {
            id: kept.id.clone(),
            kind: kept.kind.clone(),
            region: Some(REGION.to_owned()),
            server_type: kept.server_type.clone(),
            count: kept.count,
            used: kept.used,
            ends: kept.ends,
            price_per_hour: None,
            holds_machines: kept.kind.contains("capacity"),
            gets: if kept.only_named {
                Gets::Never
            } else {
                Gets::Surely
            },
        };
        let is_open = |kept: &&Kept| kept.ends.is_none_or(|end| end > self.now);
        Ok(self
            .allowance
            .reserved
            .iter()
            .filter(is_open)
            .map(one)
            .collect())
    }
}
