//! What the accounts have left, and what they billed. The third account tells neither, so the screens have a reason
//! to show.

use anyrig_store::money::{
    EnteredCredit, KeptAmount, KeptBalance, KeptBalances, KeptBill, KeptLine, KeptQuestion,
    KeptTags, Of, USD,
};
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd};
use jiff::{Timestamp, ToSpan, civil::Date, tz::TimeZone};

use crate::{
    Samples,
    servers::{self, GENERAL, MACHINES},
};

const DAY: i64 = 24 * 60;
/// A provider counts with a delay.
const COUNTED_UNTIL: i64 = -9 * 60;

fn dollars(text: &str) -> KeptAmount {
    KeptAmount::Micros(Usd::parse(text).unwrap_or_default().micros())
}

fn day(at: Timestamp) -> Date {
    at.to_zoned_datetime(TimeZone::UTC).date()
}

impl Samples<'_> {
    pub(super) fn money(&mut self) -> Result<(), Refusal> {
        let (account_id, provider, profile, ..) = MACHINES[GENERAL];
        let of = Of {
            provider,
            profile,
            account_id,
        };
        self.balance(of)?;
        self.entered("research", "Research grant", "300", 74, None)?;
        self.entered("research", "First months", "50", -9, None)?;
        self.entered("gpu", "Typed by mistake", "500", 30, Some(-3 * DAY))?;
        let this = day(self.now).first_of_month();
        let last = this.checked_sub(1.month()).unwrap_or(this);
        self.bill(of, last, true)?;
        self.bill(of, this, false)
    }

    fn balance(&self, of: Of<'_>) -> Result<(), Refusal> {
        let read_at = self.at(-50);
        let start = KeptBalance {
            id: "sample-credit-1".to_owned(),
            name: "Credit for new companies".to_owned(),
            unit: USD.to_owned(),
            left: dollars("1240.50"),
            first: Some(dollars("2000")),
            per_hour: None,
            worth: None,
            expires: Some(self.at(94 * DAY)),
            only_for: Vec::new(),
            read_at,
        };
        let all = vec![start];
        self.write.keep_balances(of, &KeptBalances { read_at, all })
    }

    /// One that a person typed in. `last_day` is in days from now, and the last one is when it was taken away again.
    fn entered(
        &mut self,
        account: &str,
        name: &str,
        amount: &str,
        last_day: i64,
        removed: Option<i64>,
    ) -> Result<(), Refusal> {
        let credit = EnteredCredit {
            id: self.id(-30 * DAY),
            account: account.to_owned(),
            name: name.to_owned(),
            unit: USD.to_owned(),
            amount: dollars(amount),
            expires_on: Some(day(self.at(last_day * DAY))),
            entered_at: self.at(-30 * DAY),
            removed_at: None,
        };
        self.write.enter_credit(&credit)?;
        match removed {
            Some(at) => self.write.remove_credit(&credit.id, self.at(at)).map(drop),
            None => Ok(()),
        }
    }

    /// The month that begins on this day. Each server stands there a little dearer than by the count here.
    fn bill(&self, of: Of<'_>, month: Date, is_final: bool) -> Result<(), Refusal> {
        let counted_until = self.at(COUNTED_UNTIL);
        let is_in = |at: Timestamp| day(at).first_of_month() == month && at < counted_until;
        let of_it = self
            .rented
            .iter()
            .filter(|one| MACHINES[one.machine].2 == of.profile && is_in(self.at(one.started)));
        let mut lines: Vec<_> = of_it
            .map(|one| {
                let cost = servers::cost(one.machine, one.until - one.started);
                KeptLine {
                    tag: Some(one.id.clone()),
                    thing: Some(one.provider_id.clone()),
                    ..line(
                        day(self.at(one.started)),
                        ("use", "server"),
                        MACHINES[one.machine].4,
                        cost.micros() / 100 * 101,
                    )
                }
            })
            .collect();
        for (kinds, what, micros) in [
            (("use", "traffic"), "Traffic to the internet", 1_840_000),
            (("tax", "other"), "Tax", 3_120_000),
            (("credit", "other"), "Credit for new companies", 5_000_000),
        ] {
            lines.push(line(month, kinds, what, micros));
        }
        let read_at = self.at(-50);
        let name = month.strftime("%Y-%m").to_string();
        let question = KeptQuestion {
            month: name.clone(),
            asked_at: read_at,
            cost: Usd::from_micros(10_000),
        };
        self.write.keep_question(of, &question)?;
        let bill = KeptBill {
            month: name,
            zone: "UTC".to_owned(),
            read_at,
            counted_until: Some(counted_until),
            is_final,
            tags: KeptTags::Seen,
            lines,
        };
        self.write.keep_bill(of, &bill)
    }
}

/// `kinds` says what kind of line it is, and what it is for.
fn line(day: Date, kinds: (&str, &str), what: &str, micros: u64) -> KeptLine {
    KeptLine {
        day,
        kind: kinds.0.to_owned(),
        part: kinds.1.to_owned(),
        tag: None::<RecordId>,
        thing: None,
        what: what.to_owned(),
        amount: Usd::from_micros(micros),
    }
}
