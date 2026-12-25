//! What is kept at a provider without a server, as every face shows it, and what of it needs a person.

use anyrig_base::{
    home::Home,
    kept_proof::{FoundKept, KeptProof, unreadable},
};
use anyrig_caps::KeptMoney;
use anyrig_store::Records;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{Kept, KeptState, SOON, What},
    record::Record,
    words::{clean, span},
};
use jiff::{SignedDuration, Timestamp};

use crate::view::{KeptView, Problem};

/// A large disk takes hours to copy. After this long the provider has most likely given up.
const LONG: SignedDuration = SignedDuration::from_hours(24);

pub(crate) fn view(money: &KeptMoney<'_>, now: Timestamp) -> KeptView {
    let (record, kept) = (money.record, money.kept);
    let account = &record.account;
    let open = record.is_open();
    KeptView {
        id: record.id.clone(),
        what: kept.what,
        name: record.name.clone(),
        project: record.project.clone(),
        labels: record.labels.clone(),
        provider: account.provider.clone(),
        account: money.account.map(ToOwned::to_owned),
        profile: account.profile.clone(),
        account_id: account.account_id.clone(),
        region: kept.region.clone(),
        state: kept.state,
        open,
        provider_id: kept.provider_id.clone(),
        of: kept.of.clone(),
        use_for: kept.use_for,
        created_at: record.created_at,
        delete_on: kept.delete_on,
        is_past: open && kept.delete_on <= now,
        is_soon: open && kept.delete_on.duration_since(now) <= SOON,
        goes_at_its_date: kept.goes_at_its_date(),
        bytes: kept.size.map(|size| size.bytes),
        counts_as: kept.counts_as(),
        read_at: kept.size.map(|size| size.at),
        size_is_most: kept.size_is_most,
        per_gib_month: kept.per_gib_month,
        per_month: money.per_month,
        cost_so_far: money.cost,
        arch: kept.arch.clone(),
        disk_gib: kept.disk_gib,
        built: kept.built.clone(),
        gone_at: kept.gone_at,
    }
}

/// The open ones first, the one whose date comes next on top. Then the past ones, newest first.
pub(crate) fn sort(all: &mut [KeptView]) {
    all.sort_by_key(|one| {
        let soonest = one.open.then_some(one.delete_on);
        (!one.open, soonest, std::cmp::Reverse(one.created_at))
    });
}

/// Proofs without any record, as after the database was lost, and what a person should know of each.
pub(crate) fn lost(
    proofs: Vec<RecordId>,
    records: &Records,
    home: &Home,
) -> (Vec<RecordId>, Vec<Problem>) {
    let (mut ids, mut problems) = (Vec::new(), Vec::new());
    for id in proofs.into_iter().filter(|id| !records.know(id)) {
        let refusal = match KeptProof::read(home, &id) {
            Ok(FoundKept::Missing) => continue,
            Ok(FoundKept::Unreadable) => unreadable(home, &id),
            Ok(FoundKept::Whole(proof)) => proof.not_recorded(),
            Err(why) => why,
        };
        problems.push(refusal.into());
        ids.push(id);
    }
    (ids, problems)
}

/// Something that bills and that waits for a person: its date comes soon or has passed, or a step of it is stuck.
pub(crate) fn problem(record: &Record, now: Timestamp) -> Option<Problem> {
    let kept = record.kept()?;
    let (word, name, id) = (kept.what.word(), clean(&record.name), &record.id);
    let waited = record.is_late(now);
    let left = kept.delete_on.duration_since(now);
    let message = match kept.state {
        KeptState::Gone => return None,
        KeptState::Wanted if waited => {
            format!("anyrig does not know whether {word} {name} was made. It may cost money")
        }
        KeptState::Ending if waited => {
            format!("anyrig cannot confirm that {word} {name} is deleted. It may still cost money")
        }
        KeptState::Making if now.duration_since(record.created_at) > LONG => {
            format!("The provider has worked on {word} {name} for more than a day")
        }
        KeptState::Ready if left <= SOON => return Some(dated(record, kept, left)),
        _ => return None,
    };
    let there = kept.provider_id.as_ref();
    let there = there.map_or_else(|| format!("the tag {id}"), Clone::clone);
    let fix = format!(
        "Delete it: anyrig {word} rm {id}. If that fails, look for {there} in the provider's own console"
    );
    Some(Refusal::new(Cause::CannotTell, message, fix).into())
}

/// The words around the date. A bucket for files is never deleted by it, so then a person has to look.
fn dated(record: &Record, kept: &Kept, left: SignedDuration) -> Problem {
    let (word, name, id) = (kept.what.word(), clean(&record.name), &record.id);
    let when = if left.is_positive() {
        format!("in {}", span(left))
    } else {
        format!("{} ago", span(left.abs()))
    };
    let message = match (kept.goes_at_its_date(), left.is_positive()) {
        (true, true) => format!("{word} {name} will be deleted {when}"),
        (true, false) if kept.what == What::Bucket => format!(
            "The date of bucket {name} was {when}. anyrig deletes it on its next start when only its own files are \
             in it, and until then it costs money"
        ),
        (true, false) => format!(
            "The date of {word} {name} was {when}. anyrig deletes it on its next start, and until then it costs \
             money"
        ),
        (false, true) => format!(
            "The date of bucket {name} comes {when}. Its files stay, and go on costing money"
        ),
        (false, false) => format!(
            "The date of bucket {name} was {when}. Its files are still there and cost money"
        ),
    };
    let fix = format!(
        "Keep it longer: anyrig {word} keep {id} --for 30d. Or delete it: anyrig {word} rm {id}"
    );
    Refusal::new(Cause::ThingsKept, message, fix).into()
}
