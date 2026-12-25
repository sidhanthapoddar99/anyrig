//! A server that is gone, and what that means for the job on it.

use anyrig_base::steps;
use anyrig_types::{
    cause::Refusal,
    record::Record,
    server::{EndedHow, LATE, Server},
    words::bytes,
};
use jiff::SignedDuration;

use crate::{
    job::{Came, Job, JobState},
    links::Told,
    ways::Jobs,
};

/// How much before its own end a server that is gone counts as one that reached it.
const NEAR: SignedDuration = SignedDuration::from_mins(3);

impl Jobs {
    /// The record of the server is closed, so its provider said that it is gone. A job that ended before stays
    /// as it ended. One that certainly ran until then goes on when a person allowed that, and otherwise it is
    /// lost.
    pub(crate) async fn server_is_gone(
        &self,
        job: &mut Job,
        record: &Record,
    ) -> Result<(), Refusal> {
        if self.find_results(job, record).await? {
            if let Some(results) = &mut job.results {
                results.are_there = true;
            }
            if !job.state.is_over() {
                job.state = JobState::Ended;
                job.why = Some(
                    "its results are in the bucket, and its code stands there with them".to_owned(),
                );
            }
            return self.close(job).await;
        }
        if job.state.is_over() {
            never_came(job);
            if !job.is_whole && job.process.is_some() {
                job.why = Some("its server was gone before all of its output was here".to_owned());
            }
            return self.close(job).await;
        }
        let how = how_it_ended(record);
        (job.state, job.why) = if job.is_to_stop {
            (JobState::Stopped, Some("it was stopped".to_owned()))
        } else {
            let told = self.ask_buckets(job, record).await?;
            let still_ran = record
                .server()
                .is_some_and(|server| still_ran(job, server, how, told));
            if told.has_ended {
                let why = "it ended by itself, and its server was gone before its code was here";
                (JobState::Ended, Some(why.to_owned()))
            } else if job.again.is_some() && how.may_go_on() && still_ran {
                return self.lose_server(job, how).await;
            } else if still_ran || !how.may_go_on() {
                (JobState::Lost, Some(how.words().to_owned()))
            } else {
                let why = "its server is gone, and nobody knows whether it had ended before that";
                (JobState::Lost, Some(why.to_owned()))
            }
        };
        never_came(job);
        self.close(job).await
    }

    /// The job goes on, and what stands here about its last server counts no more.
    async fn lose_server(&self, job: &mut Job, how: Gone) -> Result<(), Refusal> {
        job.before.extend(job.server.take());
        job.state = JobState::Waiting;
        let left = (job.out.there - job.out.here.min(job.out.there))
            + (job.err.there - job.err.here.min(job.err.there));
        job.why = Some(if left > 0 {
            // Nobody can bring that back, so it is said and not hidden.
            format!(
                "{}, with the last {} of its output",
                how.words(),
                bytes(left)
            )
        } else {
            how.words().to_owned()
        });
        job.no_room = None;
        (job.process, job.problem) = (None, None);
        (job.saves_until, job.saves_end) = (None, None);
        (job.out, job.err) = Default::default();
        self.keep(job)?;
        steps::reached("job.server-lost");
        self.go_on(job).await
    }
}

/// What was to come from a server that is gone.
fn never_came(job: &mut Job) {
    for wanted in &mut job.pulls {
        if wanted.came == Came::NotYet {
            wanted.came = Came::Never;
            wanted.why = Some("the server was gone before".to_owned());
        }
    }
}

/// Whether the job certainly still ran when its server went. One that had ended is never begun again, so what
/// nobody can tell counts as a no.
fn still_ran(job: &Job, server: &Server, how: Gone, told: Told) -> bool {
    let Some(gone_at) = server.gone_at.filter(|_| !told.has_ended) else {
        return false;
    };
    // Where something bills on after a server's own end, the record says when that was gone.
    let gone_at = gone_at.min(server.reserved_end);
    // By this computer or by the bucket. Before its server came it cannot have ended either.
    let last = job.seen_at.max(server.started_at).max(told.saved_at);
    if last.is_some_and(|last| gone_at.duration_since(last) <= LATE) {
        return true;
    }
    // A server that was taken back can be gone for hours before anybody notices. Its saves broke off while it could
    // still send, and it did not send that the job has ended. So the server went, and not the job.
    let (Some(saved_at), Some(until), Some(plan)) = (told.saved_at, job.saves_until, &job.save)
    else {
        return false;
    };
    how == Gone::TakenBack
        && server.started_at.is_some_and(|at| at < saved_at)
        && until.duration_since(saved_at) > plan.every.saturating_add(LATE)
}

/// Why the server of a job is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gone {
    TakenBack,
    /// It reached its own end, as far as anybody can tell. When its end was noticed only later, it may have gone
    /// before that, and then nobody saw the job run until the end.
    AtItsEnd,
    /// Somebody ended it, or it turned itself off, which a job may do as its last step.
    Early,
    NotKnown,
}

impl Gone {
    /// Only what nobody wanted is made good with another server. A person who ended it did not ask for one, and
    /// a job that turned its server off may be done.
    pub(crate) const fn may_go_on(self) -> bool {
        matches!(self, Self::TakenBack | Self::AtItsEnd)
    }

    const fn words(self) -> &'static str {
        match self {
            Self::TakenBack => "the provider took its server back",
            Self::AtItsEnd => "its server reached its own end",
            Self::Early => "its server was ended while it ran",
            Self::NotKnown => "its server is gone, and nobody knows why",
        }
    }
}

pub(crate) fn how_it_ended(record: &Record) -> Gone {
    let Some(server) = record.server() else {
        return Gone::NotKnown;
    };
    let is_at_end = server
        .gone_at
        .is_some_and(|gone_at| gone_at + NEAR >= server.reserved_end);
    match server.taking.ended_how {
        Some(EndedHow::TakenBack) => Gone::TakenBack,
        Some(EndedHow::ByYou) => Gone::Early,
        _ if is_at_end => Gone::AtItsEnd,
        // The provider announced it, and then the server was gone.
        _ if server.taking.notice.is_some() => Gone::TakenBack,
        Some(EndedHow::ByItself) => Gone::Early,
        Some(EndedHow::NotKnown) | None => Gone::NotKnown,
    }
}

#[cfg(test)]
mod tests {
    use anyrig_types::{money::Usd, server::*};
    use jiff::Timestamp;

    use super::*;
    use crate::{
        plan::{SavePlan, SaveTo},
        testing,
    };

    /// Another server costs money, so an end that nobody can explain starts none.
    #[test]
    fn only_a_clear_loss_starts_another_server() {
        assert!(Gone::TakenBack.may_go_on() && Gone::AtItsEnd.may_go_on());
        assert!(!Gone::Early.may_go_on() && !Gone::NotKnown.may_go_on());
    }

    /// The hour `0` is the start of the server.
    fn at(minutes: i64) -> Timestamp {
        testing::job().created_at + SignedDuration::from_mins(minutes)
    }

    fn gone(minutes: i64) -> Server {
        Server {
            state: ServerState::Gone,
            provider_id: None,
            parts: Vec::new(),
            region: "here".to_owned(),
            server_type: "small".to_owned(),
            capacity: Capacity::Spot,
            price_per_hour: Usd::ZERO,
            reserved_end: at(240),
            proved_end: None,
            started_at: Some(at(0)),
            gone_at: Some(at(minutes)),
            request: None,
            taking: Taking::default(),
        }
    }

    /// A finished command that is run again costs a server, and may undo what it did.
    #[test]
    fn a_job_that_nobody_saw_run_until_the_end_does_not_go_on() {
        let mut job = testing::job();
        job.seen_at = Some(at(60));
        let nothing = Told::default();
        // The computer was off from the first hour on, and the server came to its end after four.
        assert!(!still_ran(&job, &gone(240), Gone::AtItsEnd, nothing));
        assert!(!still_ran(&job, &gone(240), Gone::TakenBack, nothing));
        job.seen_at = Some(at(239));
        assert!(still_ran(&job, &gone(240), Gone::AtItsEnd, nothing));
        let ended = Told {
            has_ended: true,
            ..nothing
        };
        assert!(!still_ran(&job, &gone(240), Gone::AtItsEnd, ended));
    }

    #[test]
    fn the_bucket_can_say_that_a_job_ran_until_its_server_went() {
        let mut job = testing::job();
        job.save = Some(SavePlan {
            paths: vec!["out".to_owned()],
            every: SignedDuration::from_mins(10),
            to: SaveTo::Bucket("bucket".to_owned()),
            most_bytes: 1,
        });
        job.saves_until = Some(at(240));
        let saved = |minutes| Told {
            has_ended: false,
            saved_at: Some(at(minutes)),
        };
        assert!(still_ran(&job, &gone(240), Gone::AtItsEnd, saved(235)));
        // Somebody ended it in the first hour, and it was noticed after its own end.
        assert!(!still_ran(&job, &gone(240), Gone::AtItsEnd, saved(50)));
        assert!(still_ran(&job, &gone(240), Gone::TakenBack, saved(50)));
        // The addresses ran out, so nobody can tell what came after the last save.
        job.saves_until = Some(at(60));
        assert!(!still_ran(&job, &gone(240), Gone::TakenBack, saved(50)));
    }
}
