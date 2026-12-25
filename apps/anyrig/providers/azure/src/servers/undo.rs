//! Taking back a start that failed.

use anyrig_base::budget::{self, Purpose};
use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::id::RecordId;
use jiff::SignedDuration;

use crate::{call::Caller, server::Deployed};

const PAUSE: SignedDuration = SignedDuration::from_secs(5);
/// How long the group is waited for until it is gone.
const LONGEST: SignedDuration = SignedDuration::from_mins(5);

impl Caller {
    /// The same reason, marked when a machine of this start may have billed. It has to be asked before the group
    /// is deleted, because nobody can tell it afterwards.
    pub(super) async fn marked_if_it_ran(&self, tag: &RecordId, why: Failure) -> Failure {
        // Azure had no room for the machine, and what it shows of it never ran.
        if why.kind == FailureKind::NoCapacity {
            return why;
        }
        let (server, deployed) = tokio::join!(self.server(tag), self.deployed(tag));
        let is_over = matches!(deployed, Ok(Deployed::No | Deployed::Over { .. }));
        if matches!(server, Ok(None)) && is_over {
            return why;
        }
        why.after_it_ran()
    }

    /// Deletes the group of a start that failed. The reason counts as a clear no only once Azure says that the
    /// group is gone. Until then something of it may run or bill, and that is said.
    pub(super) async fn undo(&self, tag: &RecordId, why: Failure) -> Failure {
        budget::with(Purpose::End, self.taken_back(tag, why)).await
    }

    async fn taken_back(&self, tag: &RecordId, why: Failure) -> Failure {
        let still = |because: String| {
            let what = format!(
                "{}. The group of the server is still at Azure: {because}",
                why.message
            );
            Failure::new(FailureKind::NoAnswer, what)
        };
        if let Err(no) = self.delete_group(tag).await {
            return still(no.failure.message);
        }
        let begun = self.clock.now();
        while self.clock.now().duration_since(begun) < LONGEST {
            if let Ok(None) = self.group(tag).await {
                // One that was never seen may still come out of the request whose answer was lost.
                return if self.has_seen_leaving(tag) {
                    certain(why)
                } else {
                    why
                };
            }
            self.clock.sleep(PAUSE).await;
        }
        still("it takes long to delete it".to_owned())
    }
}

/// The reason of a start of which nothing is left. "It may have happened" is over then.
fn certain(why: Failure) -> Failure {
    if !why.may_have_happened() {
        return why;
    }
    let what = format!(
        "{}. Azure has deleted what it had made of the server",
        why.message
    );
    let clear = Failure::new(FailureKind::Unsupported, what);
    if why.has_run {
        let fix = "Nothing of this start is left, and the time that it ran counts against the caps. Try again, or \
                   choose another type";
        return clear.with_fix(fix).after_it_ran();
    }
    clear.with_fix("Try again. Nothing of this start is left")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_that_was_taken_back_is_a_clear_no() {
        let lost = certain(Failure::new(FailureKind::NoAnswer, "It was lost"));
        assert!(!lost.may_have_happened());
        assert!(lost.message.contains("It was lost"));
        assert!(!lost.has_run);
        let ran = certain(Failure::new(FailureKind::NoAnswer, "It was lost").after_it_ran());
        assert!(ran.has_run && !ran.may_have_happened(), "it still costs");
        let full = Failure::new(FailureKind::WrongRegion, "It is full");
        assert_eq!(certain(full.clone()), full);
    }
}
