//! The end of a rental. Vast.ai offers a renter no end time, and one that is only stopped bills on for its disk.
//! So the container destroys itself, with the small key that Vast.ai puts into it. That key can start, stop and
//! destroy this one rental and nothing else.
//!
//! The date at which the owner takes the machine back is no end of anyrig's: the rental is then only stopped.

use anyrig_provider_contract::{Failure, FailureKind, Inside};
use anyrig_types::money::Usd;
use jiff::{SignedDuration, Timestamp};

use crate::{
    VastAi,
    call::{Caller, DESTROY},
    refused::Refused,
};

/// How long after a start "there is none" says nothing yet. The number comes from Vast.ai's own answer, so it is
/// only for a list that lags behind.
const HIDDEN: SignedDuration = SignedDuration::from_mins(5);

/// The key goes in through the input of `curl`, so that no list of processes shows it.
///
/// The test asks for a running rental to run, which changes nothing and needs the same right as the end. It also
/// fails when the clock of the host is off by more than a minute, because the end is one moment of that clock.
pub(crate) const INSIDE: Inside = Inside {
    test: include_str!("inside/test.sh"),
    end: include_str!("inside/end.sh"),
};

impl Caller {
    /// Destroys exactly this rental. One that is gone already is fine.
    pub(crate) async fn destroy(&self, id: u64) -> Result<(), Refused> {
        match self
            .ask(DESTROY, &format!("/api/v0/instances/{id}/"), None)
            .await
        {
            Ok(_) => Ok(()),
            Err(refused) if refused.is_none => Ok(()),
            Err(refused) => Err(refused),
        }
    }
}

impl VastAi {
    /// True only when both ways to ask say that it is gone. A stopped rental is there and bills for its disk.
    pub(crate) async fn is_over(&self, id: u64, since: Timestamp) -> Result<bool, Refused> {
        let is_absent = self.caller.is_absent(id).await?;
        let age = self.caller.clock.now().duration_since(since);
        Ok(is_absent && age >= HIDDEN)
    }

    /// Whether the rental runs, and is paid for as it was asked for. One with a bid that nobody asked for is paused as
    /// soon as somebody bids more, and nobody would watch for that.
    pub(crate) async fn can_end_itself(&self, id: u64) -> Result<bool, Refused> {
        let Some(rental) = self.caller.rental(id).await? else {
            return Ok(false);
        };
        let asked = rental.label.as_ref().is_some_and(|label| label.is_bid);
        let is_as_asked = rental.is_bid == Some(asked);
        Ok(rental.runs() && rental.wanted.as_deref() == Some("running") && is_as_asked)
    }

    /// Refuses when its owner takes the machine back before this end, or when the credit does not reach. In both
    /// cases the rental is stopped, and its own end never comes. It also refuses one that is dearer than agreed,
    /// because Vast.ai may not have shown the price yet when it was rented.
    pub(crate) async fn lasts(&self, id: u64, end: Timestamp, most: Usd) -> Result<(), Failure> {
        let Some(rental) = self.caller.rental(id).await? else {
            let why = format!("Vast.ai does not show rental {id}");
            return Err(Failure::new(FailureKind::NoAnswer, why));
        };
        let unknown = |what: &str| {
            let why = format!("Vast.ai does not say {what} rental {id}");
            Failure::new(FailureKind::NoAnswer, why)
        };
        let until = rental
            .until
            .ok_or_else(|| unknown("how long the owner lets"))?;
        if until <= end {
            let why = format!(
                "The owner of rental {id} at Vast.ai takes the machine back at {until}, and then it is only \
                 stopped"
            );
            return Err(Failure::new(FailureKind::NoCapacity, why)
                .with_fix("Take an earlier end, and another server for the rest of the work"));
        }
        let price = rental.price.ok_or_else(|| unknown("the price of"))?;
        if let Some(why) = rental.dearer(most) {
            return Err(Failure::new(FailureKind::NoCapacity, why)
                .with_fix("Take another offer: anyrig types vast-ai"));
        }
        let mut others = self.caller.rentals().await?;
        others.retain(|one| one.id != id);
        self.caller.reaches(price, end, &others).await
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn the_calls_from_inside_show_no_key_and_name_only_this_rental() {
        for text in [INSIDE.test, INSIDE.end] {
            let read = Command::new("sh").args(["-n", "-c", text]).status();
            assert!(read.expect("sh starts").success());
            assert!(text.contains("/api/v0/instances/$CONTAINER_ID/"));
            // Only `printf`, which is a part of the shell, ever gets the key as a word.
            let calls = text
                .lines()
                .filter(|line| line.contains("CONTAINER_API_KEY"));
            assert!(
                calls
                    .into_iter()
                    .all(|line| line.contains("printf") || line.contains("[ -n"))
            );
        }
        assert!(INSIDE.end.contains("DELETE") && !INSIDE.test.contains("DELETE"));
    }

    /// Without its own number and its own key nothing is ever sent.
    #[test]
    fn without_what_vast_puts_there_the_test_fails() {
        for (id, key) in [("", "k"), ("5", ""), ("5/../6", "k"), ("C.5", "k")] {
            let mut sh = Command::new("sh");
            sh.args([
                "-c",
                &format!("curl() {{ echo sent >&2; }}\n{}", INSIDE.test),
            ]);
            sh.env("CONTAINER_ID", id).env("CONTAINER_API_KEY", key);
            let done = sh.output().expect("sh starts");
            assert!(
                !done.status.success() && done.stderr.is_empty(),
                "{id} {key}"
            );
        }
    }
}
