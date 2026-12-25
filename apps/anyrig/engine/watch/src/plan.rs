//! When the service does what. Nothing here asks a provider or waits.

use std::collections::BTreeSet;

use anyrig_actions::Open;
use anyrig_jobs::Due;
use anyrig_types::server::LATE;
use jiff::{SignedDuration, Timestamp};

/// How long after an end the service looks whether it came.
const AFTER_AN_END: SignedDuration = SignedDuration::from_secs(20);

/// How often it does each of its things.
#[derive(Clone, Copy, Debug)]
pub struct Rhythm {
    /// How often it looks whether anything changed in its home. That asks no provider.
    pub tick: SignedDuration,
    /// The longest time between two looks at the open servers.
    pub look: SignedDuration,
    /// How soon it looks at a server that it has not seen yet, and again after something could not be settled.
    /// Each time after that it is twice as long.
    pub again: SignedDuration,
    /// How often it looks at a background job. The job runs without that. But its last output is only on its server, and
    /// the job goes on with another one only when somebody saw it run shortly before this one went.
    pub job: SignedDuration,
    /// How often it looks at the fleets, the pools and the models. A server without work costs as much as a busy one.
    pub fleets: SignedDuration,
    pub prices: SignedDuration,
    /// How long it stays when there is nothing left to watch.
    pub linger: SignedDuration,
    /// How long the web page stays there after the last browser left it.
    pub page: SignedDuration,
}

impl Rhythm {
    pub const USUAL: Self = Self {
        tick: SignedDuration::from_secs(1),
        look: SignedDuration::from_mins(5),
        again: SignedDuration::from_secs(15),
        job: SignedDuration::from_mins(1),
        fleets: SignedDuration::from_secs(15),
        prices: SignedDuration::from_hours(1),
        linger: SignedDuration::from_mins(1),
        page: SignedDuration::from_mins(10),
    };

    /// How long it leaves alone what it could not settle this many times in a row.
    pub(crate) fn after(&self, troubles: u32) -> SignedDuration {
        let twice = 1_i32 << troubles.saturating_sub(1).min(10);
        (self.again * twice).min(self.look)
    }

    /// When it looks at the servers again, after a look that began at `began`, was over at `last` and saw the servers
    /// `seen`. The pauses count from its end. Each end that is due after its begin is looked at once more, because
    /// what the provider said may be older than that end.
    pub(crate) fn next(
        &self,
        (began, last): (Timestamp, Timestamp),
        open: &[Open],
        seen: &BTreeSet<String>,
        troubles: u32,
    ) -> Timestamp {
        let usual = if troubles > 0 {
            self.after(troubles)
        } else if open.iter().all(|one| seen.contains(&one.id)) {
            self.look
        } else {
            self.again
        };
        let ends = open.iter().flat_map(|one| {
            // It should be gone by the first. Past the second it is ended, because its own end did not come.
            [one.end, one.until.map(|until| until + LATE)]
        });
        let ends = ends.flatten().map(|end| end + AFTER_AN_END);
        ends.filter(|at| *at > began)
            .fold(last + usual, Timestamp::min)
    }
}

impl Rhythm {
    /// When it looks at the jobs again, after a look at `last`. It never asks a provider that way: a job is looked at on
    /// its server, and only one that lost it or needs another one leads to its provider.
    pub(crate) fn next_for_jobs(&self, last: Timestamp, jobs: &[Due]) -> Option<Timestamp> {
        let next = jobs.iter().map(|job| match (job.next_try, job.saves) {
            (Some(at), _) => at.max(last + self.again),
            (None, Some(every)) => last + every.min(self.job),
            (None, None) => last + self.job,
        });
        next.min()
    }
}

#[cfg(test)]
mod tests {
    use anyrig_types::id::RecordId;

    use super::*;

    const LAST: Timestamp = Timestamp::UNIX_EPOCH;

    fn open(end: Option<i64>, until: Option<i64>) -> Open {
        let at = |seconds| LAST + SignedDuration::from_secs(seconds);
        Open {
            id: "one".to_owned(),
            end: end.map(at),
            until: until.map(at),
            is_halfway: false,
            job: None,
        }
    }

    fn next(open: &[Open], troubles: u32) -> i64 {
        let seen = BTreeSet::from(["one".to_owned()]);
        let next = Rhythm::USUAL.next((LAST, LAST), open, &seen, troubles);
        next.duration_since(LAST).as_secs()
    }

    #[test]
    fn it_looks_every_few_minutes_and_right_after_an_end_and_when_that_is_late() {
        assert_eq!(next(&[], 0), 300);
        assert_eq!(next(&[open(Some(7200), Some(7200))], 0), 300);
        assert_eq!(next(&[open(Some(60), Some(60))], 0), 80);
        // The end is over, and the server is ended ten minutes after it.
        assert_eq!(next(&[open(Some(-500), Some(-500))], 0), 120);
        assert_eq!(next(&[open(Some(-9000), Some(-9000))], 0), 300);
        assert_eq!(next(&[open(None, None)], 0), 300, "nobody can read it");
        let new = Open {
            id: "two".to_owned(),
            ..open(Some(7200), Some(7200))
        };
        assert_eq!(next(&[new], 0), 15, "nobody has seen it yet");
    }

    /// The provider may have answered before the end, and the answer came after it.
    #[test]
    fn an_end_in_the_middle_of_a_look_is_looked_at_again_at_once() {
        let seen = BTreeSet::from(["one".to_owned()]);
        let over = LAST + SignedDuration::from_mins(65);
        let next = |began, troubles| {
            let open = [open(Some(3600), Some(3600))];
            Rhythm::USUAL.next((began, over), &open, &seen, troubles)
        };
        assert_eq!(next(LAST, 0), LAST + SignedDuration::from_secs(3620));
        assert!(next(LAST, 6) < over, "a trouble does not put it off");
        // The one after it began after the end, so it is an ordinary one again.
        assert_eq!(next(over, 0), over + Rhythm::USUAL.look);
    }

    /// A look that comes too late loses the job: nobody saw it run until its server went.
    #[test]
    fn a_job_is_looked_at_every_minute_and_one_without_a_server_when_the_next_may_be_asked_for() {
        let job = |next_try: Option<i64>, saves: Option<i64>| Due {
            id: RecordId::from_parts(1, [0; 10]),
            next_try: next_try.map(|seconds| LAST + SignedDuration::from_secs(seconds)),
            saves: saves.map(SignedDuration::from_secs),
        };
        let next = |jobs: &[Due]| {
            let next = Rhythm::USUAL.next_for_jobs(LAST, jobs);
            next.map(|next| next.duration_since(LAST).as_secs())
        };
        assert_eq!(next(&[]), None);
        assert_eq!(next(&[job(None, None)]), Some(60));
        assert_eq!(next(&[job(None, Some(600))]), Some(60));
        assert_eq!(next(&[job(Some(600), None)]), Some(600));
        assert_eq!(next(&[job(Some(600), None), job(None, None)]), Some(60));
        assert_eq!(
            next(&[job(Some(-5), None)]),
            Some(15),
            "never without a pause"
        );
        assert!(Rhythm::USUAL.job * 3 < LATE);
    }

    /// The driver of a GPU keeps no counter, so what lies between two looks is known only while they are near.
    #[test]
    fn two_looks_in_a_row_are_near_enough_for_a_gpu() {
        assert!(Rhythm::USUAL.look < anyrig_usage::between::FAR_FOR_GPU);
    }

    #[test]
    fn after_trouble_it_looks_sooner_and_then_less_and_less_often() {
        let all = [1, 2, 3, 4, 5, 6, 40].map(|troubles| next(&[], troubles));
        assert_eq!(all, [15, 30, 60, 120, 240, 300, 300]);
    }
}
