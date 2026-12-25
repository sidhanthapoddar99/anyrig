//! Work that goes on without this computer, and its output, which is never lost.
//!
//! - A job is written down before its server is asked to begin it, and it begins at most once on a server.
//! - A look at a job never starts it again after it ended or was stopped.
//! - Nothing here ends a server early while something of the job is only there.
//! - Another server for a job starts only when a person set one most and one longest time for all of them, and
//!   only once the provider says that the one before is gone. So a job never has two.
//! - It also needs somebody who saw the job run until its server went: this computer, or the bucket for its saves.
//!   Otherwise a command that had ended could be run again.
//! - A server that did not come up, or on which the job never began, is counted like any other that it had. After
//!   three such starts in a row no other one is tried.
//! - A stop is written down before anything ends. One that broke off is finished by the next look.
//! - What a job saved stays until the date of its bucket unless it ended well, and a person can fetch it by hand.

mod begin;
mod bring;
mod by_hand;
mod due;
mod fetch;
mod go_on;
mod job;
mod keep;
mod links;
mod lost;
mod made;
mod plan;
mod sending;
mod stop;
mod table;
mod tend;
mod told;
mod view;
mod ways;

#[cfg(test)]
mod testing;

pub use begin::no_job_there;
pub use by_hand::{FetchedSave, Which};
pub use due::Due;
pub use job::{Came, Job, JobState, PartOf, Results, Sent, Stream, Wanted};
pub use made::Begin;
pub use plan::{Again, Frame, InBucket, NextServer, SavePlan, SaveTo};
pub use sending::Sending;
pub use table::{DamagedJob, Listed, Save};
pub use tend::Tending;
pub use view::{JobLine, JobList, JobShown, JobsShown, LostServer, Tail};
pub use ways::Jobs;

/// How often a job's work is saved when nobody says.
pub const SAVE_EVERY: jiff::SignedDuration = jiff::SignedDuration::from_mins(10);
/// The most that one save holds when nobody says.
pub const SAVE_MOST: u64 = 20 * 1024 * 1024 * 1024;
/// The most that is kept here of each of the two streams.
pub const OUTPUT_MOST: u64 = 2 * 1024 * 1024 * 1024;
/// How much of the disk here the output of a job leaves free.
pub(crate) const LEAVES_FREE: u64 = 5 * 1024 * 1024 * 1024;
