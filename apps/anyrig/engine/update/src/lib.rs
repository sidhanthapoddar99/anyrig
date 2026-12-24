//! Keeps the installed program up to date from its releases, or takes it away.
//!
//! Nothing changes until the new program has been checked against the release's SHA256SUMS and has
//! started once. The change itself is one rename, so an error leaves the old program whole.
//!
//! The caller owns three things: where [`State`] is kept, when it asks, and what it tells a person.
//!
//! ```no_run
//! # fn main() -> Result<(), anyrig_update::Error> {
//! use anyrig_update::{Outcome, Progress, Source, State, update};
//!
//! let current = "0.1.0".parse().expect("a version");
//! let program = std::env::current_exe().expect("this program");
//! let state = State::default(); // read from where the caller keeps it
//! match update(&Source::of_this_process(), &state, &current, &program, Progress::Quiet)? {
//!     Outcome::Updated { to, .. } => println!("anyrig is now {to}"),
//!     Outcome::Newest => println!("anyrig {current} is the newest"),
//!     Outcome::Pinned => println!("anyrig stays at {current}, because it is pinned"),
//! }
//! # Ok(())
//! # }
//! ```

mod error;
mod fetch;
mod find;
mod install;
mod source;
mod state;

pub use error::{Error, Result};
pub use find::{Release, look, version};
pub use install::{Outcome, Progress, remove, update};
pub use source::{RELEASES_ENV, Source};
pub use state::State;
