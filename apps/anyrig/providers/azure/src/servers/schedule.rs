//! The end of a server: Azure's daily schedule that frees the machine at a time of day.
//!
//! It sits at Azure and works without this computer. A timer inside the server would not do, because a machine
//! that turns itself off bills on in full. The schedule frees only the machine: its disk and its address bill
//! until anyrig deletes the group.

use anyrig_provider_contract::{Ends, Failure, FailureKind, Step};
use jiff::{SignedDuration, Timestamp, civil::Time, tz::TimeZone};
use serde_json::{Value, json};

use crate::{
    call::Caller,
    group::{Id, Own, SCHEDULE_API},
    refused::{Refused, unreadable},
    server::Server,
    value::{at, text},
};

/// Azure says that a change in the last 30 minutes before the old time counts only from the next day on. Five
/// more are left for the requests themselves.
pub(crate) const SOONEST: SignedDuration = SignedDuration::from_mins(35);
/// The schedule knows only a time of day, so an end a whole day ahead could be taken for one that is now.
pub(crate) const LONGEST: SignedDuration = SignedDuration::from_hours(23);
/// What has to be left once a server is made. With less, its first end may come a day late.
pub(crate) const LEFT: SignedDuration = SignedDuration::from_mins(31);

pub(crate) const ENDS: Ends = Ends {
    shortest: SOONEST,
    longest: Some(LONGEST),
    longest_moved: Some(LONGEST),
    // The schedule takes a time of day, without seconds.
    step: Step::OfTheClock(SignedDuration::from_mins(1)),
    // Azure names no number. The delete of a group with a machine takes minutes, and longer than most steps.
    // It stays below the ten minutes after which nobody counts as being at work on a server any more, and the
    // engine counts the time of the answers in it.
    takes: SignedDuration::from_secs(9 * 60 + 30),
};

const TASK: &str = "ComputeVmShutdownTask";

/// The minute in which this end falls. It is never a later one than what was asked for.
pub(crate) fn minute(end: Timestamp) -> Timestamp {
    let second = end.as_second();
    Timestamp::from_second(second - second.rem_euclid(60)).unwrap_or(end)
}

/// As the schedule takes a time of day, in UTC.
pub(crate) fn time_of_day(end: Timestamp) -> String {
    minute(end).strftime("%H%M").to_string()
}

/// The refusal of an end that the schedule cannot hold.
pub(crate) fn holds(end: Timestamp, now: Timestamp) -> Result<(), Failure> {
    let ahead = minute(end).duration_since(now);
    if (SOONEST..=LONGEST).contains(&ahead) {
        return Ok(());
    }
    let why = "Azure can hold an end that is at least 35 minutes and at most 23 hours ahead";
    Err(Failure::new(FailureKind::Unsupported, why)
        .with_fix("Ask for a time between them. A server can get a later end while it runs"))
}

/// The next moment with this time of day.
fn next(time: &str, now: Timestamp) -> Option<Timestamp> {
    if time.len() != 4 || !time.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let time = Time::new(time[..2].parse().ok()?, time[2..].parse().ok()?, 0, 0).ok()?;
    let today = TimeZone::UTC.to_datetime(now).date();
    let of = |date: jiff::civil::Date| TimeZone::UTC.to_timestamp(date.to_datetime(time)).ok();
    match of(today)? {
        moment if moment > now => Some(moment),
        _ => of(today.tomorrow().ok()?),
    }
}

/// The end that this schedule holds for this machine. `None` when anything in it says something else than one
/// daily shutdown of exactly this machine.
fn end_in(schedule: &Value, machine: &str, now: Timestamp) -> Option<Timestamp> {
    let said = |path: &str| text(schedule, path).unwrap_or_default();
    let is = |path: &str, wanted: &str| said(path).eq_ignore_ascii_case(wanted);
    let has_no = |path: &str| at(schedule, path).is_none_or(Value::is_null);
    let holds = is("properties/status", "Enabled")
        && is("properties/taskType", TASK)
        && is("properties/timeZoneId", "UTC")
        && is("properties/provisioningState", "Succeeded")
        && is("properties/targetResourceId", machine)
        && has_no("properties/weeklyRecurrence")
        && has_no("properties/hourlyRecurrence");
    holds.then(|| next(said("properties/dailyRecurrence/time"), now))?
}

impl Caller {
    /// When Azure frees this machine, read from Azure alone.
    async fn end_of(&self, id: &Id, server: &Server) -> Result<Option<Timestamp>, Refused> {
        // A freed machine has no end ahead of it. The time of tomorrow would look like one.
        if !server.is_there()? {
            return Ok(None);
        }
        let Some(schedule) = self.own(&id.tag, Own::Schedule).await? else {
            return Ok(None);
        };
        // Whether the time has passed today is decided by Azure's clock and not by the one of this computer.
        let now = server.said_at;
        let now = now.ok_or_else(|| unreadable("show the server's end", "it has no date"))?;
        Ok(end_in(&schedule, &server.path, now))
    }

    pub(crate) async fn prove_end(&self, id: &Id) -> Result<Option<Timestamp>, Refused> {
        match self.exactly(id).await? {
            Some(server) => self.end_of(id, &server).await,
            None => Ok(None),
        }
    }

    /// Writes the new time over the old one with one request, so the server is never without an end.
    pub(crate) async fn move_end(&self, id: &Id, end: Timestamp) -> Result<(), Failure> {
        let Some(server) = self.exactly(id).await? else {
            return Err(Failure::new(
                FailureKind::Unsupported,
                "The server is not there any more, so its end cannot be moved",
            ));
        };
        if !server.is_there()? {
            let why = "Azure has freed the server already, so its end cannot be moved";
            return Err(Failure::new(FailureKind::Unsupported, why));
        }
        let now = server.said_at.unwrap_or_else(|| self.clock.now());
        holds(end, now)?;
        let old = self.end_of(id, &server).await?;
        if old.is_some_and(|old| old.duration_since(now) < SOONEST) {
            let why = "The server ends in less than 35 minutes, and Azure would take a new end only for the \
                       next day";
            return Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix("Copy your work off the server, then start another one"));
        }
        let path = format!("{}?{SCHEDULE_API}", self.own_path(&id.tag, Own::Schedule));
        let body = json!({
            "location": server.region,
            "tags": { crate::group::TAG: id.tag.as_str() },
            "properties": {
                "status": "Enabled",
                "taskType": TASK,
                "dailyRecurrence": { "time": time_of_day(end) },
                "timeZoneId": "UTC",
                "notificationSettings": { "status": "Disabled" },
                "targetResourceId": server.path,
            },
        });
        self.change("PUT", &path, Some(&body), "move the server's end")
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_time(text: &str) -> Timestamp {
        text.parse().expect("a time")
    }

    fn schedule() -> Value {
        json!({ "properties": {
            "status": "Enabled",
            "taskType": TASK,
            "timeZoneId": "UTC",
            "provisioningState": "Succeeded",
            "targetResourceId": "/Subscriptions/A/server",
            "dailyRecurrence": { "time": "1407" },
        } })
    }

    #[test]
    fn an_end_is_never_later_than_it_was_asked_for() {
        let end = at_time("2026-01-01T14:07:40.5Z");
        assert_eq!(minute(end), at_time("2026-01-01T14:07:00Z"));
        assert_eq!(time_of_day(end), "1407");
    }

    #[test]
    fn the_end_is_the_next_moment_with_that_time() {
        let machine = "/subscriptions/a/server";
        let end = |now| end_in(&schedule(), machine, at_time(now));
        assert_eq!(
            end("2026-01-01T13:00:00Z"),
            Some(at_time("2026-01-01T14:07:00Z"))
        );
        assert_eq!(
            end("2026-01-01T14:07:00Z"),
            Some(at_time("2026-01-02T14:07:00Z"))
        );
    }

    #[test]
    fn a_schedule_that_says_anything_else_is_no_end() {
        let now = at_time("2026-01-01T13:00:00Z");
        for (name, wrong) in [
            ("status", json!("Disabled")),
            ("taskType", json!("LabVmsShutdownTask")),
            ("timeZoneId", json!("Pacific Standard Time")),
            ("provisioningState", json!("Failed")),
            ("targetResourceId", json!("/subscriptions/a/other")),
            ("weeklyRecurrence", json!({ "time": "1407" })),
            ("hourlyRecurrence", json!({ "minute": 7 })),
            ("dailyRecurrence", json!({ "time": "2567" })),
            ("dailyRecurrence", Value::Null),
        ] {
            let mut schedule = schedule();
            schedule["properties"][name] = wrong;
            assert_eq!(
                end_in(&schedule, "/subscriptions/a/server", now),
                None,
                "{name}"
            );
        }
    }

    #[test]
    fn only_an_end_within_a_day_can_be_held() {
        let now = at_time("2026-01-01T13:00:00Z");
        assert!(holds(at_time("2026-01-01T13:35:00Z"), now).is_ok());
        assert!(holds(at_time("2026-01-02T12:00:59Z"), now).is_ok());
        assert!(holds(at_time("2026-01-01T13:34:59Z"), now).is_err());
        assert!(holds(at_time("2026-01-02T13:00:00Z"), now).is_err());
    }
}
