//! What a bucket, a snapshot or an image costs. It bills for its size and its time, and nobody ends it by itself,
//! so a cap sets aside what it costs ahead: a day for the one of a day, and the rest of the month for the other.

use anyrig_config::Config;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    kept::{GIB, Kept, KeptState, Size},
    money::Usd,
    record::Record,
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

use crate::{Span, month_start, too_large};

/// The hours of a month, as a cost counts them. A price is for a month of 28 to 31 days, and with the shortest
/// one no sum is ever too small.
const MONTH_HOURS: u128 = 28 * 24;

/// The hours of the longest month. What bills by the hour costs no more than that in any month.
const LONGEST_MONTH: i64 = 31 * 24;

/// What a provider's list asks for something that is no server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListPrice {
    /// For each GiB and month.
    GibMonth(Usd),
    /// For an hour, whatever its size.
    Hour(Usd),
}

/// What something costs that goes on billing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Running {
    pub per_hour: Usd,
    pub per_month: Usd,
}

impl ListPrice {
    /// Nothing when the price goes by a size that nobody knows. It counts as everything that is kept does, so one thing
    /// costs the same on every page.
    pub fn costs(self, bytes: Option<u64>) -> Result<Option<Running>, Refusal> {
        Ok(match self {
            Self::GibMonth(price) => match bytes {
                None => None,
                Some(bytes) => Some(Running {
                    per_hour: cost_of_keeping(price, bytes, SignedDuration::from_hours(1))?,
                    per_month: per_month(price, bytes)?,
                }),
            },
            Self::Hour(price) => Some(Running {
                per_hour: price,
                per_month: price
                    .per_hour_for(SignedDuration::from_hours(LONGEST_MONTH))
                    .ok_or_else(too_large)?,
            }),
        })
    }
}

/// What one kept thing costs.
#[derive(Clone, Debug)]
pub struct KeptMoney<'a> {
    pub record: &'a Record,
    pub kept: &'a Kept,
    /// The account's name in the config, and nothing when it stands there no more.
    pub account: Option<&'a str>,
    /// What it has cost until now.
    pub cost: Usd,
    /// What it costs in a month at the size that counts now. Nothing any more once it is gone.
    pub per_month: Usd,
    pub(crate) ahead: Ahead,
    sizes: &'a [Size],
    /// What the traffic of its copies cost, and when.
    sent: &'a [(Timestamp, Usd)],
    now: Timestamp,
}

/// What is set aside for it: for the next 24 hours, and until this month ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ahead {
    pub day: Usd,
    pub month: Usd,
}

impl Ahead {
    pub const fn under(self, span: Span) -> Usd {
        match span {
            Span::Day => self.day,
            Span::Month => self.month,
        }
    }
}

/// The part of a cost that is still a whole number: GiB times seconds.
fn weight(bytes: u64, time: SignedDuration) -> u128 {
    let seconds = u128::try_from(time.as_secs()).unwrap_or(0) + u128::from(time.subsec_nanos() > 0);
    u128::from(bytes.div_ceil(GIB)) * seconds
}

fn priced(per_gib_month: Usd, weight: u128) -> Result<Usd, Refusal> {
    let all = u128::from(per_gib_month.micros()).checked_mul(weight);
    let micros = all.ok_or_else(too_large)?.div_ceil(MONTH_HOURS * 3600);
    u64::try_from(micros)
        .map(Usd::from_micros)
        .map_err(|_| too_large())
}

/// What so many bytes cost for this long, each begun GiB whole and rounded up. A negative time costs nothing.
pub fn cost_of_keeping(
    per_gib_month: Usd,
    bytes: u64,
    time: SignedDuration,
) -> Result<Usd, Refusal> {
    priced(per_gib_month, weight(bytes, time))
}

/// What so many bytes cost in a month.
pub fn per_month(per_gib_month: Usd, bytes: u64) -> Result<Usd, Refusal> {
    let hours = i64::try_from(MONTH_HOURS).unwrap_or(i64::MAX);
    cost_of_keeping(per_gib_month, bytes, SignedDuration::from_hours(hours))
}

/// What a cap has to set aside for it from `now` on. A thing past its date goes on billing until somebody has
/// deleted it, so then it counts until the month's end. So does a bucket for files, which no date deletes.
pub fn ahead_of(kept: &Kept, now: Timestamp, zone: &TimeZone) -> Result<Ahead, Refusal> {
    if kept.state == KeptState::Gone {
        return Ok(Ahead::default());
    }
    let month_end = month_end(now, zone)?;
    let its_end = Some(kept.delete_on).filter(|date| *date > now && kept.goes_at_its_date());
    let until = its_end.map_or(month_end, |date| date.min(month_end));
    let cost = |time| cost_of_keeping(kept.per_gib_month, kept.counts_as(), time);
    Ok(Ahead {
        day: cost(SignedDuration::from_hours(24))?,
        month: cost(until.duration_since(now))?,
    })
}

fn month_end(now: Timestamp, zone: &TimeZone) -> Result<Timestamp, Refusal> {
    // A day more than the longest month is always in the next one.
    let next = month_start(now, zone)?
        .checked_add(SignedDuration::from_hours(32 * 24))
        .map_err(|e| Refusal::internal(format!("A month could not be counted: {e}")))?;
    month_start(next, zone)
}

impl<'a> KeptMoney<'a> {
    pub(crate) fn of(
        record: &'a Record,
        (sizes, sent): (&'a [Size], &'a [(Timestamp, Usd)]),
        config: &'a Config,
        now: Timestamp,
        zone: &TimeZone,
    ) -> Result<Option<Self>, Refusal> {
        let Some(kept) = record.kept() else {
            return Ok(None);
        };
        let account = &record.account;
        let named = config.account_of(&account.provider, &account.profile);
        let is_open = record.is_open();
        let mut money = Self {
            record,
            kept,
            account: named.map(|(name, _)| name),
            cost: Usd::ZERO,
            per_month: if is_open {
                per_month(kept.per_gib_month, kept.counts_as())?
            } else {
                Usd::ZERO
            },
            ahead: ahead_of(kept, now, zone)?,
            sizes,
            sent,
            now,
        };
        money.cost = money.before(now)?;
        Ok(Some(money))
    }

    /// When it began to bill. One that never came has cost nothing. While nobody knows whether it came, it counts
    /// from the moment it was asked for.
    fn begin(&self) -> Option<Timestamp> {
        let never_came = self.kept.state == KeptState::Gone && self.kept.made_at.is_none();
        (!never_came).then(|| self.kept.made_at.unwrap_or(self.record.created_at))
    }

    /// Whether it was there at some moment from `from` until before `to`.
    pub fn was_there(&self, from: Timestamp, to: Timestamp) -> bool {
        let until = self.kept.gone_at.unwrap_or(Timestamp::MAX);
        self.begin().is_some_and(|begin| begin < to) && until > from
    }

    /// What it had cost by `moment`. Two such sums differ by exactly what lies between them, so parts next to each
    /// other add up to the whole.
    fn before(&self, moment: Timestamp) -> Result<Usd, Refusal> {
        let Some(begin) = self.begin() else {
            return Ok(Usd::ZERO);
        };
        let end = self.kept.gone_at.unwrap_or(self.now).min(moment);
        let mut all = 0;
        let mut from = begin;
        // Nobody knows its size before the first look, so what was read there counts from its beginning.
        let mut now_is = self.sizes.first().map(|size| size.bytes);
        for size in self.sizes {
            let to = size.at.clamp(from, end.max(from));
            let largest = now_is.unwrap_or_default().max(size.bytes);
            all += weight(largest, to.duration_since(from));
            (from, now_is) = (to, Some(size.bytes));
        }
        let last = now_is.unwrap_or_else(|| self.kept.counts_as());
        all += weight(last, end.duration_since(from).max(SignedDuration::ZERO));
        let sent = self.sent.iter().filter(|(at, _)| *at <= moment);
        sent.map(|(_, cost)| *cost)
            .try_fold(priced(self.kept.per_gib_month, all)?, Usd::checked_add)
            .ok_or_else(too_large)
    }

    pub fn between(&self, from: Timestamp, to: Timestamp) -> Result<Usd, Refusal> {
        Ok(self.before(to)?.less(self.before(from)?))
    }

    /// All of it from then on.
    pub fn since(&self, from: Timestamp) -> Result<Usd, Refusal> {
        self.between(from, Timestamp::MAX)
    }

    pub const fn ahead(&self) -> Ahead {
        self.ahead
    }

    /// What it costs in an hour and in a month at the size that counts now.
    pub fn running(&self) -> Result<Running, Refusal> {
        let its = ListPrice::GibMonth(self.kept.per_gib_month);
        let its = its.costs(Some(self.kept.counts_as()))?;
        its.ok_or_else(|| Refusal::internal("A kept thing has no price"))
    }

    /// Whether the provider may bill for less than its size of now.
    pub const fn is_at_most(&self) -> bool {
        self.kept.size_is_most || self.kept.size.is_none() || self.kept.coming > 0
    }

    pub fn id(&self) -> &RecordId {
        &self.record.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 100 GiB at $0.05 are $5 a month, and never less in a longer month or for a part of a GiB.
    #[test]
    fn a_month_costs_the_price_and_a_part_of_a_gib_counts_whole() {
        let price = Usd::from_micros(50_000);
        assert_eq!(
            per_month(price, 100 * GIB).expect("a cost"),
            Usd::from_micros(5_000_000)
        );
        assert_eq!(
            per_month(price, 99 * GIB + 1).expect("a cost"),
            Usd::from_micros(5_000_000)
        );
        let second = SignedDuration::from_secs(1);
        let least = cost_of_keeping(price, 1, second).expect("a cost");
        assert_eq!(least, Usd::from_micros(1), "it is never rounded to nothing");
        assert_eq!(
            cost_of_keeping(price, 0, second).expect("a cost"),
            Usd::ZERO,
            "an empty bucket that was read as empty"
        );
        cost_of_keeping(Usd::from_micros(u64::MAX), u64::MAX, second).expect_err("too large");
    }

    #[test]
    fn a_price_of_the_list_counts_as_what_is_kept_does_and_an_unknown_size_costs_not_nothing() {
        let price = Usd::from_micros(50_000);
        let its = ListPrice::GibMonth(price).costs(Some(99 * GIB + 1));
        let its = its.expect("a cost").expect("a known size");
        assert_eq!(
            its.per_month,
            per_month(price, 99 * GIB + 1).expect("a cost")
        );
        // 5 dollars over 672 hours, rounded up.
        assert_eq!(its.per_hour, Usd::from_micros(7441));
        assert_eq!(ListPrice::GibMonth(price).costs(None).expect("none"), None);
        let hour = Usd::from_micros(5000);
        let its = ListPrice::Hour(hour).costs(None).expect("a cost");
        let month = Usd::from_micros(5000 * 744);
        assert_eq!(
            its,
            Some(Running {
                per_hour: hour,
                per_month: month
            })
        );
    }
}
