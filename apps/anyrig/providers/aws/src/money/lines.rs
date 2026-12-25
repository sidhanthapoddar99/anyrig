//! What a sum of AWS's bill is for, and whether it adds to the bill or takes away from it.

use std::collections::BTreeMap;

use anyrig_provider_contract::{Line, LineKind, Part, Thing};
use anyrig_types::{id::RecordId, money::Usd};
use jiff::civil::Date;

use super::{MICRO, decimal};
use crate::price::is_usage;

/// One sum of one day: its two groups and the amount as AWS writes it.
pub(super) struct Sum {
    pub(super) day: Date,
    pub(super) keys: [String; 2],
    pub(super) amount: String,
}

/// The amount to the nearest millionth of a dollar, and whether it is below nothing. `None` for less than half of one.
fn amount(text: &str) -> Result<Option<(bool, Usd)>, String> {
    let (is_below, parts) = decimal(text).ok_or_else(|| format!("{text:?} is no amount"))?;
    let micros = (parts + MICRO / 2) / MICRO;
    let micros = u64::try_from(micros).map_err(|_| format!("{text} is too large"))?;
    Ok((micros > 0).then(|| (is_below, Usd::from_micros(micros))))
}

/// A sum below nothing takes something away, such as a discount. It is called a credit then, so the whole is right
/// whatever AWS calls it. `key` is the tag by which AWS summed.
pub(super) fn used_line(key: &str, sum: Sum) -> Result<Option<Line>, String> {
    let [tag, usage] = sum.keys;
    let front = format!("{key}$");
    let tag = tag
        .strip_prefix(&front)
        .ok_or_else(|| format!("a sum in it has the tag {tag:?}"))?;
    // Somebody may have written another text into the tag. The cost is real all the same.
    let tag: Option<RecordId> = tag.parse().ok();
    Ok(amount(&sum.amount)?.map(|(is_below, amount)| Line {
        day: sum.day,
        part: part(&usage),
        what: usage,
        kind: if is_below {
            LineKind::Credit
        } else {
            LineKind::Use
        },
        tag,
        amount,
        thing: None,
    }))
}

pub(super) fn other_line(sum: Sum) -> Result<Option<Line>, String> {
    let [kind, service] = sum.keys;
    let Some((is_below, amount)) = amount(&sum.amount)? else {
        return Ok(None);
    };
    let kind = match (kind.as_str(), is_below) {
        ("Credit", true) => LineKind::Credit,
        ("Refund", true) => LineKind::Refund,
        // A tax that is given back takes away, as a refund does.
        ("Tax", true) => LineKind::Refund,
        ("Tax", false) => LineKind::Tax,
        // A credit that is taken back costs.
        ("Credit" | "Refund", false) => LineKind::Use,
        (other, _) => {
            return Err(format!(
                "it has a sum for {other:?}, which nobody asked for"
            ));
        }
    };
    Ok(Some(Line {
        day: sum.day,
        what: service,
        kind,
        part: Part::Other,
        tag: None,
        amount,
        thing: None,
    }))
}

/// What AWS's word for a use stands for. The short name of a region can be in front of it.
fn part(usage: &str) -> Part {
    let base = usage.split_once(':').map_or(usage, |(base, _)| base);
    if ["BoxUsage", "SpotUsage"]
        .iter()
        .any(|own| is_usage(base, own))
    {
        return Part::Of(Thing::Server);
    }
    let known: BTreeMap<_, _> = [
        ("EBS:SnapshotUsage", Part::Of(Thing::Snapshot)),
        ("EBS:VolumeUsage.gp3", Part::Of(Thing::Disk)),
        ("PublicIPv4:IdleAddress", Part::Of(Thing::Address)),
        ("PublicIPv4:InUseAddress", Part::Of(Thing::Address)),
    ]
    .into();
    let found = known.iter().find(|(own, _)| is_usage(usage, own));
    if let Some((_, part)) = found {
        return *part;
    }
    // S3 has a word for each of its storage classes and one for each kind of request.
    if ["TimedStorage-", "Requests-Tier"]
        .iter()
        .any(|own| usage.contains(own))
    {
        return Part::Of(Thing::Bucket);
    }
    if usage.contains("DataTransfer-") || usage.ends_with("-Bytes") {
        Part::Traffic
    } else {
        Part::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sum(first: &str, second: &str, amount: &str) -> Sum {
        Sum {
            day: "2026-12-01".parse().expect("a day"),
            keys: [first.to_owned(), second.to_owned()],
            amount: amount.to_owned(),
        }
    }

    #[test]
    fn what_takes_away_is_never_added() {
        let used = |amount| {
            used_line(
                "anyrig-server",
                sum("anyrig-server$", "BoxUsage:t3.micro", amount),
            )
        };
        let line = used("0.0104").expect("read").expect("a line");
        assert_eq!(
            (line.kind, line.amount),
            (LineKind::Use, Usd::from_micros(10_400))
        );
        assert_eq!((line.tag, line.part), (None, Part::Of(Thing::Server)));
        let line = used("-1.5").expect("read").expect("a line");
        assert_eq!(
            (line.kind, line.amount),
            (LineKind::Credit, Usd::from_micros(1_500_000))
        );
        assert!(used("a lot").is_err());
        let other = |kind, amount| other_line(sum(kind, "Amazon EC2", amount));
        assert_eq!(
            other("Tax", "2").expect("read").expect("a line").kind,
            LineKind::Tax
        );
        assert_eq!(
            other("Credit", "-2").expect("read").expect("a line").kind,
            LineKind::Credit
        );
        assert!(other("Usage", "2").is_err());
    }

    #[test]
    fn a_use_is_known_with_the_short_name_of_its_region() {
        for (usage, its) in [
            ("BoxUsage:g5.xlarge", Part::Of(Thing::Server)),
            ("EUC1-SpotUsage:g5.xlarge", Part::Of(Thing::Server)),
            ("EUC1-EBS:VolumeUsage.gp3", Part::Of(Thing::Disk)),
            ("EBS:SnapshotUsage", Part::Of(Thing::Snapshot)),
            ("EUC1-DataTransfer-Out-Bytes", Part::Traffic),
            ("EUC1-TimedStorage-ByteHrs", Part::Of(Thing::Bucket)),
            ("TimedStorage-SIA-ByteHrs", Part::Of(Thing::Bucket)),
            ("EUC1-Requests-Tier1", Part::Of(Thing::Bucket)),
            ("CPUCredits:t3", Part::Other),
        ] {
            assert_eq!(part(usage), its, "{usage}");
        }
    }
}
