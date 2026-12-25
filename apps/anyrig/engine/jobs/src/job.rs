//! What is written down about a background job.

use anyrig_types::{
    cause::Refusal,
    id::{NodeId, RecordId},
    own::Process,
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    plan::{Again, InBucket, SavePlan},
    sending::Sending,
};

/// The version of a job's own shape. An old one stays readable, so a later version only adds fields that may be
/// missing.
pub(crate) const VERSION: u32 = 1;

/// Where a job stands. A crash can stop anyrig between any two of these, so each one says what the next look has
/// to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum JobState {
    /// It is written down, and the server may have been asked to begin it.
    Starting,
    Running,
    /// Its server is gone and its work is saved. It goes on when the next server is there.
    Waiting,
    /// The command ended by itself, whatever its code.
    Ended,
    /// Somebody stopped it.
    Stopped,
    /// Nobody saw how it ended, or it never began.
    Lost,
    /// Another server would cost more than the job may.
    OutOfMoney,
    /// Another server would run past the time of the job.
    OutOfTime,
    /// No other server came up, however often it was asked for one.
    NoServer,
}

impl JobState {
    /// Whether nothing of it runs any more, and nothing will.
    pub const fn is_over(self) -> bool {
        !matches!(self, Self::Starting | Self::Running | Self::Waiting)
    }

    /// The word that every screen shows.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Waiting => "waiting for a server",
            Self::Ended => "ended",
            Self::Stopped => "stopped",
            Self::Lost => "lost",
            Self::OutOfMoney => "out of money",
            Self::OutOfTime => "out of time",
            Self::NoServer => "without a server",
        }
    }
}

/// One of the two streams that a job prints, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Stream {
    pub here: u64,
    /// By the last word of the server.
    pub there: u64,
}

/// Something on the server that comes back once the job has ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Wanted {
    pub from: String,
    /// The real path here.
    pub to: String,
    /// Whether all of it is on this computer, and only its own name may be missing.
    #[serde(default)]
    pub is_here: bool,
    pub came: Came,
    /// Why it did not come.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Came {
    NotYet,
    Whole,
    /// A job that failed had not made it.
    NotThere,
    /// It will not come, and `why` says the reason.
    Never,
}

/// The folder that was copied to the server before the job began, so that another server gets it too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sent {
    pub from: String,
    pub to: String,
}

/// Where the results go when the job has ended, without this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Results {
    pub bucket: InBucket,
    /// Whether the server said that all of them are there.
    pub are_there: bool,
}

/// What else this job is a part of, such as a task of a fleet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PartOf {
    pub kind: String,
    pub id: String,
}

/// A command that goes on without this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Job {
    pub version: u32,
    pub id: RecordId,
    /// The computer that started it, and the only one that may change it.
    pub owner: NodeId,
    /// The beginning of its command.
    pub name: String,
    pub project: Option<String>,
    /// The one that it runs on now. Nothing while it waits for the next one.
    pub server: Option<RecordId>,
    /// The servers that it lost, oldest first.
    pub before: Vec<RecordId>,
    pub command: Vec<String>,
    /// The folder that was asked for. Nothing for the one of the last push.
    pub folder: Option<String>,
    /// The folder that it runs in, as the server says it.
    pub runs_in: Option<String>,
    pub sent: Option<Sent>,
    pub state: JobState,
    #[schemars(with = "String")]
    pub created_at: Timestamp,
    #[schemars(with = "String")]
    pub changed_at: Timestamp,
    /// By the server's clock, on its first server.
    #[schemars(with = "Option<String>")]
    pub started_at: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub ended_at: Option<Timestamp>,
    /// Its own code. Nothing when nobody saw how it ended.
    pub exit_code: Option<i32>,
    /// Whether it certainly never began, so that nothing of it was done.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub never_began: bool,
    /// Why there is no code, or what a person should know of the end.
    pub why: Option<String>,
    /// The process on the server.
    pub process: Option<Process>,
    pub out: Stream,
    pub err: Stream,
    /// Whether the two files here hold all of the output, as the SHA-256 of both sides shows.
    pub is_whole: bool,
    /// How that was found out: `sha-256`, or `size` where the server has no program for the first.
    pub checked_by: Option<String>,
    /// Why no more of the output comes here.
    pub no_room: Option<String>,
    /// The last line that it printed, cleaned and cut.
    pub last_line: String,
    pub pulls: Vec<Wanted>,
    /// Whether its server ends once everything is here.
    pub ends_server: bool,
    /// When anyrig last heard of it.
    #[schemars(with = "Option<String>")]
    pub seen_at: Option<Timestamp>,
    /// How far the server's clock was from this computer's, when that is over a minute, in seconds.
    pub clock_off: Option<i64>,
    /// Why the last look brought nothing.
    pub problem: Option<Refusal>,
    pub save: Option<SavePlan>,
    /// The number of the save that it went on from. 0 for none.
    pub saved: u64,
    /// Until when the server can send saves.
    #[schemars(with = "Option<String>")]
    pub saves_until: Option<Timestamp>,
    /// The end of the server that the addresses there were made for.
    #[schemars(with = "Option<String>")]
    pub saves_end: Option<Timestamp>,
    pub results: Option<Results>,
    /// What went out of the server that it is on now.
    #[serde(default)]
    pub sending: Sending,
    pub again: Option<Again>,
    /// Whether somebody asked to stop it. From then on no other server starts for it, also when nobody could
    /// reach its own.
    #[serde(default)]
    pub is_to_stop: bool,
    pub part_of: Option<PartOf>,
    /// When its output and its files were here, and what should follow it was done.
    #[schemars(with = "Option<String>")]
    pub finished_at: Option<Timestamp>,
}

impl Job {
    /// True while something of it may run, or something of it is not here.
    pub const fn is_open(&self) -> bool {
        self.finished_at.is_none()
    }

    /// Every server that it had, oldest first.
    pub fn servers(&self) -> impl Iterator<Item = &RecordId> {
        self.before.iter().chain(&self.server)
    }

    /// Whether everything that was wanted from its server is here, or in the bucket for it.
    pub fn has_all(&self) -> bool {
        let is_there = self.results.as_ref().is_some_and(|its| its.are_there);
        let is_here = self.is_whole && self.pulls.iter().all(|one| one.came != Came::NotYet);
        let is_missing = self.pulls.iter().any(|one| one.came == Came::Never);
        is_there || (is_here && !is_missing)
    }

    /// How long it ran, on all its servers together.
    pub fn took(&self, now: Timestamp) -> Option<SignedDuration> {
        let to = match self.ended_at {
            Some(ended_at) => ended_at,
            None if self.state.is_over() => return None,
            None => now,
        };
        Some(
            to.duration_since(self.started_at?)
                .max(SignedDuration::ZERO),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The output was paid for, and a server that is ended early takes it along.
    #[test]
    fn a_job_has_all_only_when_nothing_of_it_is_left_on_the_server() {
        let mut job = crate::testing::job();
        assert!(!job.has_all());
        job.is_whole = true;
        assert!(job.has_all());
        let wanted = |came| Wanted {
            from: "out".to_owned(),
            to: "/x/out".to_owned(),
            is_here: false,
            came,
            why: None,
        };
        for (came, has_all) in [
            (Came::NotYet, false),
            (Came::Never, false),
            (Came::NotThere, true),
            (Came::Whole, true),
        ] {
            job.pulls = vec![wanted(came)];
            assert_eq!(job.has_all(), has_all, "{came:?}");
        }
        job.pulls = vec![wanted(Came::Never)];
        job.results = Some(Results {
            bucket: InBucket {
                id: job.id.clone(),
                name: "b".to_owned(),
            },
            are_there: true,
        });
        assert!(job.has_all());
    }
}
