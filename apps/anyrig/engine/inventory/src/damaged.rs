//! Records that cannot be read. Each may hide a server or a cost, so no sum and no cap may look whole
//! beside one.

use anyrig_caps::Hidden;
use anyrig_store::Damaged;
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};
use jiff::Timestamp;

use crate::view::Problem;

/// How many servers a sentence names.
const NAMED: usize = 3;

const UPDATE: &str = "Update anyrig, and it can be read again: anyrig update";

/// Those that may be a server that still costs money.
pub(crate) fn open_servers(damaged: &[Damaged]) -> impl Iterator<Item = &Damaged> {
    damaged
        .iter()
        .filter(|one| one.open && one.may_be_a_server())
}

/// Buckets, snapshots and images that may still cost money.
pub(crate) fn open_kept(damaged: &[Damaged]) -> impl Iterator<Item = &Damaged> {
    damaged.iter().filter(|one| one.open && one.is_kept())
}

/// Each open one, and together those past servers and kept things whose cost is missing since `from`. What was set aside for a
/// server is of no use once that is gone, so `is_missed` says whether an open server misses it.
pub(crate) fn problems(
    damaged: &[Damaged],
    is_missed: bool,
    hidden: &[Hidden<'_>],
    from: Timestamp,
) -> Vec<Problem> {
    let mut out: Vec<_> = damaged
        .iter()
        .filter(|one| one.open && (is_missed || one.kind != "reservation"))
        .map(|one| still_open(one).into())
        .collect();
    let (newer, broken): (Vec<_>, Vec<_>) = hidden
        .iter()
        .filter(|one| one.is_unknown(from))
        .partition(|one| one.is_newer);
    out.extend(unknown_costs(&newer).map(Problem::from));
    out.extend(unknown_costs(&broken).map(Problem::from));
    out
}

fn still_open(one: &Damaged) -> Refusal {
    let (id, why, provider) = (&one.id, &one.why, &one.account.provider);
    let there = one
        .provider_id
        .clone()
        .unwrap_or_else(|| format!("anyrig-{id}"));
    let name = clean(&one.account.profile);
    let (message, fix) = if one.is_an_own_server() {
        (
            format!("The record of your own server {name} ({id}) cannot be read: {why}"),
            format!(
                "Take that record out: anyrig server forget {id}. Then confirm the server again: anyrig server \
                 confirm {name}"
            ),
        )
    } else if one.is_about_an_own_server() {
        (
            format!(
                "Record {id} of a command or a copy on your own server {name} cannot be read: {why}"
            ),
            format!(
                "No rented server hangs on it. Look what still runs there: anyrig exec {name} -- ps -ef"
            ),
        )
    } else if one.is_kept() {
        (
            format!(
                "The record {id} of a bucket, snapshot or image at {provider} cannot be read: {why}. It may still \
                 cost money"
            ),
            // Any of the three commands takes the ID, because the proof says what it is.
            format!(
                "Delete it: anyrig snapshot rm {id}. If that fails, look for the tag {id} in the provider's own \
                 console"
            ),
        )
    } else if one.may_be_a_server() {
        (
            format!(
                "The record of server {there} at {provider} cannot be read: {why}. The server may still \
                 cost money"
            ),
            format!(
                "End it: anyrig down {id}. If that fails, look for {there} in the provider's own console"
            ),
        )
    } else {
        (
            format!("Record {id} of a server at {provider} cannot be read: {why}"),
            "Look for its server in the provider's own console, and end it there".to_owned(),
        )
    };
    let fix = if one.is_newer { UPDATE.to_owned() } else { fix };
    Refusal::new(Cause::RecordDamaged, message, fix)
}

/// One problem for all of them, because an older anyrig may not be able to read any past record.
fn unknown_costs(records: &[&Hidden<'_>]) -> Option<Refusal> {
    let first = records.first()?;
    let (one, many) = match (
        records.iter().any(|one| !one.is_kept),
        records.iter().any(|one| one.is_kept),
    ) {
        (true, false) => ("server", "servers"),
        (false, _) => ("bucket, snapshot or image", "buckets, snapshots or images"),
        (true, true) => ("server or kept thing", "servers and kept things"),
    };
    let what = match records.len() {
        1 => format!("A record of a past {one} cannot be read, so what it cost is not known"),
        count => {
            format!("{count} records of past {many} cannot be read, so what they cost is not known")
        }
    };
    let message = format!("{what}: {}", first.why);
    if first.is_newer {
        return Some(Refusal::new(Cause::RecordDamaged, message, UPDATE));
    }
    let ids: Vec<_> = records
        .iter()
        .filter_map(|one| one.provider_id)
        .take(NAMED)
        .collect();
    let which = if ids.is_empty() {
        first.id.to_owned()
    } else {
        ids.join(", ")
    };
    Some(Refusal::new(
        Cause::RecordDamaged,
        message,
        format!(
            "Look for {which} in the provider's own bill, and write down what it did cost: anyrig cost{} \
             <dollars>. Until then the caps cannot say what is left, for as long as its time counts",
            if records.len() == 1 {
                format!(" {}", first.id)
            } else {
                " <ID>".to_owned()
            }
        ),
    ))
}
