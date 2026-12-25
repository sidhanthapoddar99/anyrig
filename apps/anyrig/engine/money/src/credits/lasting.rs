//! What is left of the credits that a person typed in, by anyrig's own count of what was used.

use std::collections::BTreeSet;

use anyrig_store::money::EnteredCredit;
use anyrig_types::{cause::Refusal, units::Rate};
use jiff::{Timestamp, ToSpan};

use super::{
    CreditView, Known, Source,
    told::{blank, dated},
};
use crate::{Desk, grants::Lot, keep, month::start_of};

/// One credit with what is left of it, in the number that it is kept in.
pub(super) struct Lasting {
    pub(super) credit: EnteredCredit,
    left: u64,
    expires: Option<Timestamp>,
}

impl Lasting {
    pub(super) fn of(desk: Desk<'_>, credit: EnteredCredit) -> Result<Self, Refusal> {
        let expires = credit.expires_on.map(|day| {
            // It holds until the end of its last day here.
            let next = day.checked_add(1.day());
            let next =
                next.map_err(|e| Refusal::internal(format!("A day could not be counted: {e}")))?;
            start_of(next, desk.zone)
        });
        Ok(Self {
            left: keep::shown(&credit.amount, &credit.unit, None).number(),
            expires: expires.transpose()?,
            credit,
        })
    }

    /// The moment from which nothing goes off it any more.
    fn until(&self) -> Option<Timestamp> {
        let ends = self.expires.into_iter().chain(self.credit.removed_at);
        ends.min()
    }

    fn pays_at(&self, moment: Timestamp) -> bool {
        self.credit.entered_at <= moment && self.until().is_none_or(|until| moment < until)
    }

    pub(super) fn known(&self, desk: Desk<'_>, rate: Option<&Rate>) -> Known {
        let credit = &self.credit;
        let first = keep::shown(&credit.amount, &credit.unit, rate);
        let left = first.same_unit(self.left);
        let lots = vec![Lot {
            left: self.left,
            got: None,
            expires: self.expires,
        }];
        let view = CreditView {
            id: credit.id.as_str().to_owned(),
            name: credit.name.clone(),
            source: Source::Entered,
            first: Some(first),
            at_most: true,
            ..blank(left)
        };
        // An expired one stays under "expired", with what was left of it then.
        dated(desk, view, lots, Some(credit.entered_at))
    }
}

/// Takes what was used off the credits, and each part of it only once: several credits of one account would
/// otherwise all pay for the same server. At any moment the one that expires first pays, as in the warnings.
/// `used_since` says what was used of a unit from a moment on.
pub(super) fn use_up(
    credits: &mut [Lasting],
    used_since: impl Fn(&str, Timestamp) -> Result<u64, Refusal>,
) -> Result<(), Refusal> {
    credits.sort_by_key(|one| (one.expires.is_none(), one.expires, one.credit.entered_at));
    let units: BTreeSet<_> = credits.iter().map(|one| one.credit.unit.clone()).collect();
    for unit in units {
        let mut its: Vec<_> = credits.iter_mut().collect();
        its.retain(|one| one.credit.unit == unit);
        // Between two of these moments the same credits pay.
        let starts = its.iter().map(|one| one.credit.entered_at);
        let moments: BTreeSet<_> = starts
            .chain(its.iter().filter_map(|one| one.until()))
            .collect();
        let mut moments = moments.into_iter().peekable();
        while let Some(from) = moments.next() {
            let later = match moments.peek() {
                Some(to) => used_since(&unit, *to)?,
                None => 0,
            };
            let mut used = used_since(&unit, from)?.saturating_sub(later);
            for one in its.iter_mut().filter(|one| one.pays_at(from)) {
                let part = used.min(one.left);
                one.left -= part;
                used -= part;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyrig_base::random;
    use anyrig_store::money::{KeptAmount, USD};

    use super::*;

    fn at(day: &str) -> Timestamp {
        format!("{day}T00:00:00Z").parse().expect("a time")
    }

    fn credit(amount: u64, entered: &str, expires: Option<&str>) -> Lasting {
        Lasting {
            credit: EnteredCredit {
                id: random::record_id(at(entered)).expect("an ID"),
                account: "work".to_owned(),
                name: "Mine".to_owned(),
                unit: USD.to_owned(),
                amount: KeptAmount::Micros(amount),
                expires_on: None,
                entered_at: at(entered),
                removed_at: None,
            },
            left: amount,
            expires: expires.map(at),
        }
    }

    /// Uses up 300 on the third of January and 300 more on the fifth.
    fn left(mut credits: Vec<Lasting>) -> Vec<u64> {
        let used = |_: &str, from: Timestamp| {
            let days = [at("2027-01-03"), at("2027-01-05")];
            Ok(300 * days.into_iter().filter(|day| *day >= from).count() as u64)
        };
        use_up(&mut credits, used).expect("a sum");
        credits.iter().map(|one| one.left).collect()
    }

    #[test]
    fn what_was_used_goes_off_one_credit_and_not_off_each() {
        let soon = || credit(300, "2027-01-01", Some("2027-02-01"));
        let late = || credit(500, "2027-01-01", Some("2027-07-01"));
        assert_eq!(left(vec![late(), soon()]), [0, 200]);
        // One that is over pays for nothing more, and one that came later paid for nothing before.
        let over = credit(900, "2027-01-01", Some("2027-01-04"));
        assert_eq!(left(vec![over, late()]), [600, 200]);
        let new = credit(500, "2027-01-04", None);
        assert_eq!(left(vec![soon(), new]), [0, 200]);
        // What went off one before it was removed goes off no other.
        let mut gone = soon();
        gone.credit.removed_at = Some(at("2027-01-04"));
        assert_eq!(left(vec![gone, late()]), [0, 200]);
    }
}
