//! Between what a provider answers and the words in which the database keeps it. A word that nobody knows is
//! an error, because a line that is left out would look like a cheaper month.

use anyrig_provider_contract::{Amount, Balance, Bill, Line, LineKind, Part, Tags, Thing, Worth};
use anyrig_store::money::{KeptAmount, KeptBalance, KeptBill, KeptLine, KeptTags, USD};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    units::Rate,
    words::{is_unseen, plain},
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
            Tags::SeenOfServers { fix } => KeptTags::SeenOfServers { fix: words(&fix) },
            Tags::CannotTell => KeptTags::CannotTell,
            Tags::NotSwitchedOn { fix } => KeptTags::NotSwitchedOn { fix: words(&fix) },
        },
        lines: bill.lines.into_iter().map(line).collect::<Result<_, _>>()?,
    })
}

/// The longest text of a provider that is kept. Longer than any name, and short enough for a screen.
const LONGEST: usize = 200;
/// The longest ID. Some clouds write a whole path as one.
const LONGEST_ID: usize = 2000;

/// A text of the provider as it may stand on one line of a screen or a file.
fn words(text: &str) -> String {
    plain(text).chars().take(LONGEST).collect()
}

/// An ID is compared, so it is never cut or changed. One that cannot be right names nothing.
fn id(text: String) -> Option<String> {
    let is_sound = text.len() <= LONGEST_ID && !text.is_empty() && !text.contains(is_unseen);
    is_sound.then_some(text)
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
        thing: line.thing.and_then(id),
        what: words(&line.what),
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
        id: words(&balance.id),
        name: words(&balance.name),
        left: amount(&balance.left),
        first: same(balance.first),
        per_hour: same(balance.per_hour),
        worth: worth.map(|Worth { each, from, as_of }| (each, words(&from), as_of)),
        expires: balance.expires,
        only_for: balance.only_for.iter().map(|its| words(its)).collect(),
        read_at: balance.as_of,
        unit: words(&unit),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// What a provider sends goes to a terminal, a page and a file.
    #[test]
    fn a_text_of_a_bill_is_harmless_and_an_id_is_whole_or_nothing() {
        let of = |what: &str, thing: &str| {
            line(Line {
                day: "2026-01-01".parse().expect("a day"),
                what: what.to_owned(),
                kind: LineKind::Use,
                part: Part::Other,
                tag: None,
                amount: Usd::from_micros(5),
                thing: Some(thing.to_owned()),
            })
            .expect("a line")
        };
        let kept = of("a\u{1b}[2J\nb\u{202e}c", "vol-1");
        assert_eq!(kept.what, "a?[2J?b?c");
        assert_eq!(kept.thing.as_deref(), Some("vol-1"));
        assert_eq!(kept.amount, Usd::from_micros(5), "its amount still counts");
        let long = "x".repeat(1_000_000);
        assert_eq!(of(&long, &long).what.len(), LONGEST);
        for wrong in [long.as_str(), "vol-1\n", "vol\u{200b}-1", ""] {
            assert_eq!(of("", wrong).thing, None);
        }
        let kept = balance(Balance {
            id: "id\n1".to_owned(),
            name: "a\tname".to_owned(),
            left: Amount::Units {
                name: "units\u{7}".to_owned(),
                thousandths: 1500,
                worth: Some(Worth {
                    each: Usd::from_micros(1),
                    from: "some\nbody".to_owned(),
                    as_of: None,
                }),
            },
            first: Some(Amount::Usd(Usd::from_micros(9))),
            only_for: vec!["one\rthing".to_owned()],
            per_hour: None,
            expires: None,
            as_of: Timestamp::UNIX_EPOCH,
        });
        assert_eq!((kept.id.as_str(), kept.name.as_str()), ("id?1", "a?name"));
        assert_eq!((kept.unit.as_str(), kept.first), ("units?", None));
        assert_eq!(kept.only_for, ["one?thing"]);
        assert_eq!(kept.worth.expect("a rate").1, "some?body");
    }
}
