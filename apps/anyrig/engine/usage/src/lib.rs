//! How busy each server is, and what a job really used.
//!
//! Nothing here starts, ends, stops or shortens a server, and nothing here asks a provider unless a person
//! wants today's prices. It looks at the servers that run, says which of them do nothing, and says after a run
//! which machine would have done. What nobody saw is "not known", never a zero, and never "idle": a wrong
//! "idle" makes a person end a server that works.

pub mod advice;
pub mod alongside;
pub mod ask;
pub mod between;
pub mod fit;
pub mod hours;
pub mod idle;
pub mod prices;
pub mod run_use;
pub mod runs;
pub mod seen;
pub mod thin;
pub mod view;
pub mod watch;

mod notice;
mod of_reports;
mod of_run;
mod of_servers;
mod work;

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;

pub use notice::notices;
pub use of_reports::hours_seen;
pub use of_run::of_run;
pub use of_servers::{Asked, of_servers};
