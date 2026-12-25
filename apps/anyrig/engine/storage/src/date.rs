//! The date of what is kept. Everything has one, because a thing without a date is forgotten and bills for years.
//!
//! No provider deletes a snapshot or an image at a date, so anyrig does it at its next run after it. Until then the
//! caps count it.

use anyrig_base::{kept_proof::FoundKept, kept_proof::KeptProof, steps};
use anyrig_config::Config;
use anyrig_provider_contract::{AgeRule, FailureKind};
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{DAY, KeptState, SAVES, UseFor, What},
    money::Usd,
    record::Record,
    words::{clean, count},
};
use jiff::Timestamp;

use crate::{Keeping, another_computers, fresh, kept_mut, kept_of, not_kept};

/// The days that each kind is kept when nobody says: a snapshot, an image, a bucket for saves and one for files.
/// A snapshot is there to go on soon. An image and files have to last.
pub const DAYS: [u32; 4] = [14, 90, 30, 90];

/// The date that something gets when nobody names one. It is never later than the config allows.
pub fn by_default(
    what: What,
    use_for: Option<UseFor>,
    config: &Config,
    now: Timestamp,
) -> Timestamp {
    let days = match (what, use_for) {
        (What::Snapshot, _) => DAYS[0],
        (What::Image, _) => DAYS[1],
        (What::Bucket, Some(UseFor::Saves)) => DAYS[2],
        (What::Bucket, _) => DAYS[3],
    };
    in_days(now, days.min(config.caps.keep_days))
}

/// The latest date that something may get today.
pub fn latest(config: &Config, now: Timestamp) -> Timestamp {
    in_days(now, config.caps.keep_days)
}

fn in_days(now: Timestamp, days: u32) -> Timestamp {
    let days = i32::try_from(days).unwrap_or(i32::MAX);
    now.checked_add(DAY * days).unwrap_or(Timestamp::MAX)
}

/// Refuses a date that has passed, or that is later than the config allows.
pub(crate) fn check(config: &Config, now: Timestamp, date: Timestamp) -> Result<(), Refusal> {
    if date <= now {
        return Err(Refusal::new(
            Cause::Usage,
            "That date has passed",
            "Name a later one, or delete the thing now with rm",
        ));
    }
    // A minute of room, because the clock goes on between the words and this check.
    if date.duration_since(latest(config, now)).as_secs() > 60 {
        let days = count(config.caps.keep_days as usize, "day");
        return Err(Refusal::new(
            Cause::CapReached,
            format!("caps.keep_days in config.toml allows at most {days} from now"),
            "Name an earlier date and move it again before it comes, or raise caps.keep_days",
        ));
    }
    Ok(())
}

impl Keeping<'_> {
    /// Moves the date. Only a command that names the thing does that, and never by itself. It gives what a person has to
    /// know beside it too.
    pub async fn keep_until(
        &self,
        id: &RecordId,
        date: Timestamp,
    ) -> Result<(Record, Option<Refusal>), Refusal> {
        let _lock = self.lock(id)?;
        let Some(Row::Sound(record)) = self.read(id)? else {
            return Err(not_kept(id));
        };
        if record.owner != *self.node {
            return Err(another_computers(id, record.owner.as_str()));
        }
        let now = self.clock.now();
        check(self.config, now, date)?;
        let kept = kept_of(&record)?;
        if !matches!(kept.state, KeptState::Making | KeptState::Ready) {
            return Err(Refusal::new(
                Cause::NotHealthy,
                format!(
                    "{} is {}, so its date cannot move",
                    record.name,
                    kept.state.word()
                ),
                "See how it stands: anyrig status",
            ));
        }
        self.same_account(&record.account.account_id).await?;
        let (use_for, provider_id) = (kept.use_for, kept.provider_id.clone());
        // The provider's own rule first when the date moves out, because it would delete saves that somebody just
        // asked to keep.
        let mut note = None;
        if use_for == Some(UseFor::Saves)
            && let Some(bucket) = &provider_id
        {
            note = self.rule_for_saves(bucket, &record, date).await?;
        }
        // A cap of a month can have to hold more now, so it is asked in the change that writes the date.
        let record = self.store.write(|write| {
            let records = write.list(false)?;
            let mut record = fresh(write, id)?;
            let before = kept_of(&record)?.clone();
            kept_mut(&mut record)?.delete_on = date;
            record.changed_at = now;
            self.room_for_more(&records, &before, &record, Usd::ZERO)?;
            write.put(&record)?;
            Ok(record)
        })?;
        steps::reached("keep.date-moved");
        if let FoundKept::Whole(mut proof) = KeptProof::read(self.home, id)? {
            proof.delete_on = date;
            proof.write(self.home)?;
        }
        Ok((record, note))
    }

    /// Lets the provider delete what anyrig saves in a bucket too, so that it goes also when this computer is never
    /// turned on again. The files that a person puts beside the saves are in no rule. A provider that cannot do that is
    /// no error: anyrig deletes the saves at the date. It gives what a person has to know about the rules there.
    ///
    /// The provider counts the age of each file and knows no date. So the days go from when the bucket was made, because
    /// its first save has to live until the date as well.
    pub(crate) async fn rule_for_saves(
        &self,
        bucket: &str,
        record: &Record,
        date: Timestamp,
    ) -> Result<Option<Refusal>, Refusal> {
        let hours = date.duration_since(record.created_at).as_hours().max(0);
        // Whole days and one more, because a part of a day would be cut off the last one.
        let days = u32::try_from(hours / 24 + 1).unwrap_or(u32::MAX);
        match self.buckets()?.delete_after(bucket, SAVES, days).await {
            Err(why) if why.kind == FailureKind::Unsupported => Ok(None),
            answer => Ok(note(&record.name, &answer?)),
        }
    }
}

/// What a person has to know about the rules of a bucket for saves.
fn note(name: &str, rule: &AgeRule) -> Option<Refusal> {
    let name = clean(name);
    if !rule.sooner.is_empty() {
        let all = rule.sooner.iter().map(|one| {
            let its = one.rule.as_deref();
            let its = its.map_or_else(|| "one without a name".to_owned(), clean);
            one.days.map_or_else(
                || format!("{its}, which goes by something else than the age"),
                |days| format!("{its}, after {}", count(days as usize, "day")),
            )
        });
        let all: Vec<_> = all.collect();
        return Some(Refusal::new(
            Cause::NotSetUp,
            format!(
                "Bucket {name} has a rule that anyrig did not write and that deletes its saves too early: {}",
                all.join(". And ")
            ),
            "Change that rule in the provider's own console, or save into another bucket",
        ));
    }
    (!rule.is_shown).then(|| {
        Refusal::new(
            Cause::CannotTell,
            format!(
                "The provider took the rule that deletes old saves in bucket {name}, and does not show it yet"
            ),
            "Nothing needs to be done. It is looked at again before the next start",
        )
    })
}

#[cfg(test)]
mod tests {
    use anyrig_provider_contract::Sooner;

    use super::*;

    #[test]
    fn a_rule_of_a_person_is_named_before_one_that_only_does_not_show_yet() {
        let mut rule = AgeRule {
            is_shown: true,
            sooner: Vec::new(),
        };
        assert_eq!(note("runs", &rule), None);
        rule.is_shown = false;
        assert_eq!(
            note("runs", &rule).expect("a note").cause,
            Cause::CannotTell
        );
        rule.sooner = vec![
            Sooner {
                rule: Some("tidy".to_owned()),
                days: Some(1),
            },
            Sooner {
                rule: None,
                days: None,
            },
        ];
        let said = note("runs", &rule).expect("a note").message;
        let end = "too early: tidy, after 1 day. And one without a name, which goes by something else than the age";
        assert!(said.ends_with(end), "{said}");
    }
}
