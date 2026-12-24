//! Records that cannot be read. Each may hide a server or a cost, so no sum and no cap may look whole
//! beside one.

use anyrig_store::Damaged;
use anyrig_types::cause::{Cause, Refusal};
use jiff::Timestamp;

use crate::view::Problem;

/// How many servers a sentence names.
const NAMED: usize = 3;

const UPDATE: &str = "Update anyrig, and it can be read again: anyrig update";

/// Whether something is missing from what was spent since `from`. A closed record counts as long as its
/// server can have cost something in that time. It may belong to any account, because a row whose body is
/// damaged proves nothing else about itself.
pub(crate) fn hides_a_cost(damaged: &[Damaged], from: Timestamp) -> bool {
    damaged.iter().any(|one| counts(one, from))
}

fn counts(one: &Damaged, from: Timestamp) -> bool {
    one.may_hold_a_cost() && (one.open || one.changed_at >= from)
}

/// Those that may be a server that still costs money.
pub(crate) fn open_servers(damaged: &[Damaged]) -> impl Iterator<Item = &Damaged> {
    damaged
        .iter()
        .filter(|one| one.open && one.may_be_a_server())
}

/// Each open one, and together those closed ones whose cost is missing since `from`.
pub(crate) fn problems(damaged: &[Damaged], from: Timestamp) -> Vec<Problem> {
    let mut out: Vec<_> = damaged
        .iter()
        .filter(|one| one.open)
        .map(|one| still_open(one).into())
        .collect();
    let (newer, broken): (Vec<_>, Vec<_>) = damaged
        .iter()
        .filter(|one| !one.open && counts(one, from))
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
    let (message, fix) = if one.may_be_a_server() {
        (
            format!(
                "The record of server {there} at {provider} cannot be read: {why}. The server may still \
                 cost money"
            ),
            format!("Look for {there} in the provider's own console, and end it there"),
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
fn unknown_costs(records: &[&Damaged]) -> Option<Refusal> {
    let first = records.first()?;
    let what = match records.len() {
        1 => "A record of a past server cannot be read, so what it cost is not known".to_owned(),
        many => {
            format!("{many} records of past servers cannot be read, so what they cost is not known")
        }
    };
    let message = format!("{what}: {}", first.why);
    if first.is_newer {
        return Some(Refusal::new(Cause::RecordDamaged, message, UPDATE));
    }
    let ids: Vec<_> = records
        .iter()
        .filter_map(|one| one.provider_id.as_deref())
        .take(NAMED)
        .collect();
    let which = if ids.is_empty() {
        first.id.clone()
    } else {
        ids.join(", ")
    };
    Some(Refusal::new(
        Cause::RecordDamaged,
        message,
        format!(
            "Look for {which} in the provider's own bill. The caps cannot say what is left until the month \
             it ended in is over"
        ),
    ))
}
