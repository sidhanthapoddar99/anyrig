//! Why one server or one kept thing costs something else on the bill than in anyrig's count.

use std::collections::BTreeMap;

use anyrig_caps::{KeptMoney, Money, sum};
use anyrig_provider_contract::{LineKind, Part, Thing};
use anyrig_store::money::{KeptBill, KeptLine};
use anyrig_types::{cause::Refusal, money::Usd};
use jiff::{SignedDuration, Timestamp, civil::Date, tz::TimeZone};

use super::{
    Gap, Name, ThingBill,
    sides::{is_machine, net},
};

/// A line, and what it is for.
pub(super) type Read<'a> = (LineKind, Part, &'a KeptLine);

/// One server and its lines on the bill.
pub(super) struct Its<'a, 'b> {
    pub(super) money: &'a Money<'b>,
    pub(super) lines: Vec<Read<'a>>,
}

/// The same for a bucket, a snapshot or an image.
pub(super) struct ItsKept<'a, 'b> {
    pub(super) money: &'a KeptMoney<'b>,
    pub(super) lines: Vec<Read<'a>>,
}

/// What these lines use in the parts and on the days that `which` takes.
fn used(lines: &[Read<'_>], which: impl Fn(Part, Date) -> bool) -> i128 {
    lines
        .iter()
        .filter(|(kind, part, line)| *kind == LineKind::Use && which(*part, line.day))
        .map(|(_, _, line)| i128::from(line.amount.micros()))
        .sum()
}

/// All that these lines use. Nothing when there is none, which is not the same as 0.
fn billed(lines: &[Read<'_>]) -> Result<Option<Usd>, Refusal> {
    let used = lines.iter().filter(|(kind, _, _)| *kind == LineKind::Use);
    let used = sum(used.map(|(_, _, line)| line.amount))?;
    Ok((!lines.is_empty()).then_some(used))
}

/// Each line and the count itself are cut to a millionth.
fn is_rounding(gap: i128, lines: &[Read<'_>]) -> bool {
    let many = i128::try_from(lines.len()).unwrap_or(i128::MAX);
    gap != 0 && gap.abs() <= many.saturating_add(1) && !lines.is_empty()
}

fn micros(usd: Usd) -> i128 {
    i128::from(usd.micros())
}

/// What each name adds to the count to come to the bill, in millionths of a dollar.
#[derive(Default)]
pub(super) struct Sums(BTreeMap<Name, i128>);

impl Sums {
    pub(super) fn add(&mut self, name: Name, micros: i128) {
        *self.0.entry(name).or_default() += micros;
    }

    pub(super) fn all(&self) -> i128 {
        self.0.values().sum()
    }

    /// The largest first. A name without an amount says nothing.
    pub(super) fn gaps(&self) -> Result<Vec<Gap>, Refusal> {
        let mut gaps = Vec::new();
        for (name, micros) in self.0.iter().filter(|(_, micros)| **micros != 0) {
            gaps.push(Gap {
                name: *name,
                title: name.title().to_owned(),
                amount: net(*micros)?,
                says: name.says().to_owned(),
            });
        }
        gaps.sort_by_key(|gap| std::cmp::Reverse(gap.amount.amount));
        Ok(gaps)
    }
}

impl Its<'_, '_> {
    /// What the bill uses for it in the parts and on the days that `which` takes.
    fn used(&self, which: impl Fn(Part, Date) -> bool) -> i128 {
        used(&self.lines, which)
    }

    /// What its disks and addresses cost after the day on which it ended. On that day itself, and in a sum over a
    /// whole month, nobody can tell them from the time when it ran, which the price at the start covers. And when the
    /// machine was billed after that day too, it was the server that stayed.
    fn stayed(&self, zone: &TimeZone) -> i128 {
        let Some(gone) = self.money.server.gone_at else {
            return 0;
        };
        let last = gone.to_zoned_datetime(zone.clone()).date();
        if self.used(|part, day| day > last && part == Part::Of(Thing::Server)) > 0 {
            return 0;
        }
        let is_left = |part| matches!(part, Part::Of(Thing::Disk | Thing::Address));
        self.used(|part, day| day > last && is_left(part))
    }

    pub(super) fn row(&self, (from, to): (Timestamp, Timestamp)) -> Result<ThingBill, Refusal> {
        Ok(ThingBill {
            id: self.money.record.id.clone(),
            kind: "server".to_owned(),
            name: self.money.record.name.clone(),
            counted: self.money.cost.map(|cost| cost.between(from, to)),
            billed: billed(&self.lines)?,
        })
    }

    /// Adds what this server explains of the difference. What it leaves out ends up as not explained.
    pub(super) fn explain(
        &self,
        bill: &KeptBill,
        (zone, (from, to)): (&TimeZone, (Timestamp, Timestamp)),
        sums: &mut Sums,
    ) -> Result<(), Refusal> {
        sums.add(Name::Traffic, self.used(|part, _| part == Part::Traffic));
        let stayed = self.stayed(zone);
        sums.add(Name::Storage, stayed);
        let Some(cost) = self.money.cost else {
            return Ok(());
        };
        let counted = micros(cost.between(from, to));
        let until = bill.counted_until.unwrap_or(to).clamp(from, to);
        let late = micros(cost.between(until, to));
        sums.add(Name::NotYet, -late);
        let machine = self.used(|part, _| is_machine(part)) - stayed;
        let mut gap = machine - (counted - late);

        // Only what the count has above the time that the server really ran comes from the first hour.
        let hour =
            i64::try_from(cost.seconds_between(Timestamp::MIN, Timestamp::MAX)).unwrap_or(i64::MAX);
        if gap < 0 && hour < SignedDuration::from_hours(1).as_secs() {
            let ran = cost.seconds_between(from, until);
            let ran = SignedDuration::from_secs(i64::try_from(ran).unwrap_or(i64::MAX));
            let price = self.money.server.price_per_hour.per_hour_for(ran);
            let exact = price.map_or(counted - late, micros);
            let above = (counted - late - exact).max(0);
            let part = gap.max(-above);
            sums.add(Name::FirstHour, part);
            gap -= part;
        }
        if is_rounding(gap, &self.lines) {
            sums.add(Name::Rounding, gap);
            return Ok(());
        }
        // The price at the start is the most that an hour can cost, so nothing explains what is above it.
        if gap < 0 {
            if bill.counted_until.is_none() && !bill.is_final {
                sums.add(Name::PerhapsNotYet, gap);
            } else if machine > 0 {
                // Below it another price does. With no line at all nothing does.
                sums.add(Name::OtherPrice, gap);
            }
        }
        Ok(())
    }
}

impl ItsKept<'_, '_> {
    pub(super) fn row(&self, (from, to): (Timestamp, Timestamp)) -> Result<ThingBill, Refusal> {
        Ok(ThingBill {
            id: self.money.id().clone(),
            kind: self.money.kept.what.word().to_owned(),
            name: self.money.record.name.clone(),
            counted: Some(self.money.between(from, to)?),
            billed: billed(&self.lines)?,
        })
    }

    /// Adds what this one explains of the difference. What it leaves out ends up as not explained.
    pub(super) fn explain(
        &self,
        bill: &KeptBill,
        (from, to): (Timestamp, Timestamp),
        sums: &mut Sums,
    ) -> Result<(), Refusal> {
        let traffic = used(&self.lines, |part, _| part == Part::Traffic);
        sums.add(Name::Traffic, traffic);
        let until = bill.counted_until.unwrap_or(to).clamp(from, to);
        let late = micros(self.money.between(until, to)?);
        sums.add(Name::NotYet, -late);
        let counted = micros(self.money.between(from, to)?) - late;
        let gap = used(&self.lines, |part, _| part != Part::Traffic) - counted;
        if self.lines.is_empty() {
            sums.add(Name::KeptWithoutLine, gap);
        } else if is_rounding(gap, &self.lines) {
            sums.add(Name::Rounding, gap);
        } else if gap < 0 && bill.counted_until.is_none() && !bill.is_final {
            sums.add(Name::PerhapsNotYet, gap);
        } else if gap < 0 {
            sums.add(Name::KeptForLess, gap);
        }
        // The count is the most that its bytes can cost, so nothing explains what is above it, such as many requests.
        Ok(())
    }
}
