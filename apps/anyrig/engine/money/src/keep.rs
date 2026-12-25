//! Between what a provider answers and the words in which the database keeps it. A word that nobody knows is
//! an error, because a line that is left out would look like a cheaper month.

use anyrig_provider_contract::{Amount, Balance, Bill, Line, LineKind, Part, Tags, Thing, Worth};
use anyrig_store::money::{KeptAmount, KeptBalance, KeptBill, KeptLine, KeptTags, USD};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    units::Rate,
};

use jiff::Timestamp;

use crate::{Month, view::Shown};

const KINDS: [(LineKind, &str); 4] = [
    (LineKind::Use, "use"),
    (LineKind::Tax, "tax"),
    (LineKind::Credit, "credit"),
    (LineKind::Refund, "refund"),
];

const PARTS: [(Part, &str); 9] = [
    (Part::Of(Thing::Server), "server"),
    (Part::Of(Thing::Disk), "disk"),
    (Part::Of(Thing::Address), "address"),
    (Part::Of(Thing::Snapshot), "snapshot"),
    (Part::Of(Thing::Image), "image"),
    (Part::Of(Thing::Bucket), "bucket"),
    (Part::Of(Thing::Group), "group"),
    (Part::Traffic, "traffic"),
    (Part::Other, "other"),
];

/// `now` is when it was read by this computer's clock, because its age decides whether to ask again.
pub(crate) fn bill(
    bill: Bill,
    month: Month,
    zone: &str,
    now: Timestamp,
) -> Result<KeptBill, Refusal> {
    Ok(KeptBill {
        month: month.to_string(),
        zone: zone.to_owned(),
        read_at: now,
        counted_until: bill.counted_until,
        is_final: bill.is_final,
        tags: match bill.tags {
            Tags::Seen => KeptTags::Seen,
            Tags::CannotTell => KeptTags::CannotTell,
            Tags::NotSwitchedOn { fix } => KeptTags::NotSwitchedOn { fix },
        },
        lines: bill.lines.into_iter().map(line).collect::<Result<_, _>>()?,
    })
}

fn line(line: Line) -> Result<KeptLine, Refusal> {
    let kind = KINDS.iter().find(|(kind, _)| *kind == line.kind);
    let part = PARTS.iter().find(|(part, _)| *part == line.part);
    let (Some((_, kind)), Some((_, part))) = (kind, part) else {
        return Err(Refusal::internal("A line of a bill is of no known kind"));
    };
    Ok(KeptLine {
        day: line.day,
        kind: (*kind).to_owned(),
        part: (*part).to_owned(),
        tag: line.tag,
        thing: line.thing,
        what: line.what,
        amount: line.amount,
    })
}

/// What a kept line is for.
pub(crate) fn read(line: &KeptLine) -> Result<(LineKind, Part), Refusal> {
    let kind = KINDS.iter().find(|(_, word)| *word == line.kind);
    let part = PARTS.iter().find(|(_, word)| *word == line.part);
    let known = kind.zip(part);
    known
        .map(|((kind, _), (part, _))| (*kind, *part))
        .ok_or_else(|| {
            Refusal::new(
                Cause::DatabaseNewer,
                format!(
                    "A line of the bill is a {} of a {}, and this anyrig does not know that",
                    line.kind, line.part
                ),
                "Update anyrig: anyrig update",
            )
        })
}

pub(crate) fn balance(balance: Balance) -> KeptBalance {
    let worth = match &balance.left {
        Amount::Units { worth, .. } => worth.clone(),
        Amount::Usd(_) => None,
    };
    let unit = match &balance.left {
        Amount::Units { name, .. } => name.clone(),
        Amount::Usd(_) => USD.to_owned(),
    };
    // Another amount of the same balance counts only in the same unit. In another one it would be read as this.
    let same = |other: Option<Amount>| {
        let other = other?;
        let its = match &other {
            Amount::Units { name, .. } => name.as_str(),
            Amount::Usd(_) => USD,
        };
        (its == unit).then(|| amount(&other))
    };
    KeptBalance {
        id: balance.id,
        name: balance.name,
        left: amount(&balance.left),
        first: same(balance.first),
        per_hour: same(balance.per_hour),
        worth: worth.map(|Worth { each, from, as_of }| (each, from, as_of)),
        expires: balance.expires,
        only_for: balance.only_for,
        read_at: balance.as_of,
        unit,
    }
}

fn amount(amount: &Amount) -> KeptAmount {
    match amount {
        Amount::Usd(usd) => KeptAmount::Micros(usd.micros()),
        Amount::Units { thousandths, .. } => KeptAmount::Thousandths(*thousandths),
    }
}

/// An amount as every screen shows it.
pub(crate) fn shown(amount: &KeptAmount, unit: &str, rate: Option<&Rate>) -> Shown {
    match amount {
        KeptAmount::Micros(micros) => Shown::dollars(Usd::from_micros(*micros)),
        KeptAmount::Thousandths(thousandths) => Shown::units(unit, *thousandths, rate.cloned()),
    }
}
