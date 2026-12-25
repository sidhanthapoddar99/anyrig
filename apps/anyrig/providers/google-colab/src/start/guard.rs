//! What keeps the person's Google account far from the pattern after which people were blocked: one session at a
//! time, no start after a sign of a block, and a pause after Colab had no machine.
//!
//! The engine counts the starts of an hour and of a day by [`LIMITS`], because it has the records. No setting
//! makes any of these numbers larger.
//!
//! These are rules about an account that can be blocked, and they only ever refuse. What all programs share after a
//! word of too many requests is another matter: it lasts a minute at most and holds back only who looks around. So a
//! start that came past it is still refused here.

use anyrig_provider_contract::{
    Failure, FailureKind,
    link::{Blocked, Limits, way_out},
};
use anyrig_types::words::span;
use jiff::{SignedDuration, Timestamp};

use crate::{
    Colab,
    google::call::{BLOCKED, Caller},
    google::refused::{Refused, What, short},
    google::runtime::Runtime,
    start::notes::{Block, Notes, Pauses, Sign},
    units::Reading,
    units::offers::{Tier, card_of, name_of},
    units::uses::shown,
};

/// Google publishes no number. People were blocked after many short sessions and after three at once.
pub(crate) const LIMITS: Limits = Limits {
    at_once: Some(1),
    starts_an_hour: Some(4),
    starts_a_day: Some(10),
    longest: Some(LONGEST_OF_ALL),
};
/// What Colab's own page says for everybody, and promises to nobody.
const LONGEST: SignedDuration = SignedDuration::from_hours(12);
/// What the same page says for the plan Pro+. No plan has more.
const LONGEST_OF_ALL: SignedDuration = SignedDuration::from_hours(24);
/// How long nothing is asked for again after Google has refused it.
const PAUSE: SignedDuration = SignedDuration::from_mins(10);
/// The pause with this name holds for every card.
const EVERY: &str = "every";

/// How long a session of this plan may be asked for.
const fn longest(tier: &Tier) -> SignedDuration {
    match tier {
        Tier::ProPlus => LONGEST_OF_ALL,
        Tier::Free | Tier::Pro | Tier::Other(_) => LONGEST,
    }
}

/// How long a session of this account can live, whoever ends it. What a lost session has cost is counted by this,
/// so a plan that nobody knows is taken for the one with the longest time.
pub(crate) const fn can_live(tier: Option<&Tier>) -> SignedDuration {
    match tier {
        Some(Tier::Free | Tier::Pro) => LONGEST,
        Some(Tier::ProPlus | Tier::Other(_)) | None => LONGEST_OF_ALL,
    }
}

/// Whether the plan lets a session live from `since` until `end`.
pub(crate) fn lives_until(tier: &Tier, since: Timestamp, end: Timestamp) -> Result<(), Failure> {
    let (longest, asked) = (longest(tier), end.duration_since(since));
    if asked <= longest {
        return Ok(());
    }
    let why = format!(
        "Colab ends a session of the plan {} after {} at most and promises not even that, and this one is to run \
         for {}",
        short(tier.word()),
        span(longest),
        span(asked)
    );
    Err(Failure::new(FailureKind::Unsupported, why)
        .with_fix(format!("Ask for {} or less", span(longest))))
}

/// Refuses a start while a sign of a block stands, and while this card or every card has its pause.
pub(crate) fn may_ask(
    notes: &Notes,
    owner: &str,
    name: &str,
    now: Timestamp,
) -> Result<(), Failure> {
    is_not_blocked(notes, owner)?;
    has_no_pause(&notes.pauses(owner)?, name, now)
}

fn has_no_pause(pauses: &Pauses, name: &str, now: Timestamp) -> Result<(), Failure> {
    let left = |card: &str| {
        let until = pauses.get(card).filter(|until| now < **until)?;
        // A clock that was set back would make the pause endless.
        Some(until.duration_since(now).min(PAUSE))
    };
    let (what, left, other) = if let Some(left) = left(EVERY) {
        ("the last start", left, "")
    } else if let Some(left) = left(card_of(name)) {
        (
            card_of(name),
            left,
            " for the same card, or choose another one yourself",
        )
    } else {
        return Ok(());
    };
    let why = format!(
        "Google said no to {what} a few minutes ago, and asking on and on can get an account blocked"
    );
    Err(Failure::new(FailureKind::NoCapacity, why).with_fix(format!("Wait {}{other}", span(left))))
}

/// No answer of Google takes the block away, however good it is. Only a person can look at the account, and says so
/// when they lift it.
pub(crate) fn is_not_blocked(notes: &Notes, owner: &str) -> Result<(), Failure> {
    match notes.sign(owner)? {
        Some(sign) => Err(told(sign).refusal(crate::NAME, crate::NAME)),
        None => Ok(()),
    }
}

fn told(sign: Sign) -> Blocked {
    let damaged = || {
        let why =
            "anyrig's own note about it is damaged, so nobody can say any more what Google said";
        why.to_owned()
    };
    let since = sign.block.as_ref().map(|block| block.at);
    Blocked {
        since,
        why: sign.block.map_or_else(damaged, |block| block.why),
        look: BLOCKED.to_owned(),
        mark: sign.mark,
    }
}

impl Colab {
    pub(crate) async fn sign_of_a_block(&self) -> Result<Option<Blocked>, Failure> {
        let owner = self.caller.owner().await?;
        Ok(self.caller.notes.sign(&owner)?.map(told))
    }

    pub(crate) async fn lift_block(&self, seen: &Blocked) -> Result<(), Failure> {
        let owner = self.caller.owner().await?;
        if self.caller.notes.remove_block(&owner, &seen.mark).await? {
            return Ok(());
        }
        let why = "Another sign of a block has come since you were asked, so anyrig still starts nothing there";
        Err(Failure::new(FailureKind::NotAllowed, why).with_fix(way_out(&seen.look, crate::NAME)))
    }
}

/// Refuses a start while Colab counts more sessions than its list shows. People had such a session left over: it
/// uses units, and a second one beside it is what gets an account blocked.
pub(crate) fn is_all_listed(reading: &Reading, listed: usize) -> Result<(), Failure> {
    let counted = usize::try_from(reading.sessions).unwrap_or(usize::MAX);
    if counted <= listed {
        return Ok(());
    }
    let why = format!(
        "Colab counts {counted} running and lists {listed}, and what runs there uses {} compute units an hour. \
         anyrig keeps to one session at a time",
        shown(reading.per_hour)
    );
    Err(Failure::new(FailureKind::QuotaFull, why).with_fix(
        "Look for it on https://colab.research.google.com and end it there. When you ended one just now, wait \
         until this shows none: colab --auth=adc usage",
    ))
}

/// Refuses a start while any session runs, also one from the browser. Colab lets most accounts have one graphics
/// card at a time, and says no number.
pub(crate) fn is_free(sessions: &[Runtime], own: &str) -> Result<(), Failure> {
    let Some(other) = sessions.iter().find(|session| session.id != own) else {
        return Ok(());
    };
    let card = other.spec.as_ref().and_then(name_of);
    let card = card.unwrap_or_else(|| "a machine that Google did not name".to_owned());
    let whose = if other.tag().is_some() {
        "a session of anyrig"
    } else {
        "a session that anyrig did not start, such as one from the browser,"
    };
    let why = format!(
        "Colab runs {whose} already, with {}. anyrig keeps to one at a time",
        short(&card)
    );
    Err(Failure::new(FailureKind::QuotaFull, why)
        .with_fix("Use the session that runs, because it can take many commands, or end it first"))
}

impl Caller {
    /// Writes down what a refusal says about the account, so that nothing asks again at once. The refusal comes
    /// back, with a word when that did not work.
    pub(crate) async fn learn(&self, owner: &str, name: &str, refused: Refused) -> Failure {
        let mut failure = refused.failure;
        let written = match refused.what {
            What::Block => {
                failure.fix = Some(way_out(BLOCKED, crate::NAME));
                let block = Block {
                    at: self.clock.now(),
                    why: failure.message.clone(),
                    again: None,
                };
                self.notes.write_block(owner, &block).await
            }
            What::NotNow | What::NotOffered => self.pause(owner, card_of(name)).await,
            What::Full => self.pause(owner, EVERY).await,
            _ => return failure,
        };
        if let Err(not_written) = written {
            failure.message.push_str(&format!(
                ". anyrig could not write that down, so start nothing more there yourself: {not_written}"
            ));
        }
        failure
    }

    async fn pause(&self, owner: &str, card: &str) -> Result<(), Failure> {
        let now = self.clock.now();
        let change = |pauses: &mut Pauses| {
            pauses.retain(|_, until| *until > now);
            pauses.insert(card.to_owned(), now + PAUSE);
        };
        self.notes.change_pauses(owner, change).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_holds_for_both_sizes_of_a_card_and_for_no_other() {
        let now = Timestamp::UNIX_EPOCH;
        let mut pauses = Pauses::from([("a100".to_owned(), now + PAUSE)]);
        assert!(has_no_pause(&pauses, "a100", now).is_err());
        assert!(has_no_pause(&pauses, "a100-highmem", now).is_err());
        assert!(has_no_pause(&pauses, "t4", now).is_ok());
        assert!(has_no_pause(&pauses, "a100", now + PAUSE).is_ok());
        pauses.insert(EVERY.to_owned(), now + PAUSE);
        assert!(has_no_pause(&pauses, "t4", now).is_err());
    }

    #[test]
    fn only_pro_plus_runs_for_a_day() {
        let now = Timestamp::UNIX_EPOCH;
        let end = now + SignedDuration::from_hours(13);
        assert!(lives_until(&Tier::Pro, now, end).is_err());
        assert!(lives_until(&Tier::ProPlus, now, end).is_ok());
        assert!(lives_until(&Tier::Pro, now, now + LONGEST).is_ok());
    }

    #[test]
    fn a_plan_that_nobody_knows_can_live_the_longest() {
        assert_eq!(can_live(None), LONGEST_OF_ALL);
        let new = Tier::Other("SUBSCRIPTION_TIER_NEW".to_owned());
        assert_eq!(can_live(Some(&new)), LONGEST_OF_ALL);
        assert_eq!(can_live(Some(&Tier::Pro)), LONGEST);
    }

    #[test]
    fn a_session_that_no_list_shows_is_one_too_many() {
        let reading = |sessions: u32| Reading {
            left: 1_000_000,
            per_hour: 10_050,
            sessions,
        };
        assert!(is_all_listed(&reading(1), 0).is_err());
        assert!(is_all_listed(&reading(1), 1).is_ok());
        assert!(is_all_listed(&reading(0), 0).is_ok());
    }
}
