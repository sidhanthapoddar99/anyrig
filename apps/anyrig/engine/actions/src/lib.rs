//! Starting, extending and ending a server on behalf of a person: what stands around the lifecycle of one.
//!
//! The command line, the terminal UI and the web page all go through here. What was left out of a request is
//! filled in here, what it would do is put into numbers and words here, and here stands what a person has to
//! agree to first. A rule about money or about an end stands once, so no face can forget it.
//!
//! A person at a screen goes on while a server starts, so a screen gives the work to [`jobs::Jobs`], which
//! does it on a thread of its own.

mod ask;
mod engine;
mod room;
mod share;
mod whose;

pub mod accounts;
pub mod beforehand;
pub mod calls;
pub mod end;
pub mod everything;
pub mod extend;
pub mod find;
pub mod form;
pub mod given;
pub mod jobs;
pub mod need;
pub mod project;
pub mod quota;
pub mod reserved;
pub mod start;
pub mod types;

pub use engine::{Engine, Open, Providers, Settled, Settling, run};
pub use room::{CapLeft, covers};
