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
mod lists;
mod places;
mod room;
mod settle;
mod share;
#[cfg(test)]
mod testing;
mod whose;

pub mod accounts;
pub mod beforehand;
pub mod block;
pub mod calls;
pub mod choose;
pub mod container;
pub mod cost;
pub mod end;
pub mod everything;
pub mod extend;
pub mod find;
pub mod form;
pub mod frame;
pub mod given;
pub mod jobs;
pub mod kept;
pub mod login;
pub mod money;
pub mod oneshot;
pub mod own;
pub mod prices;
pub mod project;
pub mod quota;
pub mod regions;
pub mod reserved;
pub mod start;
pub mod strangers;
pub mod tool;
pub mod types;

pub use engine::{Engine, Opener, Providers, run};
pub use lists::{ANY, Asking};
pub use room::{CapLeft, covers};
pub use settle::{Login, Open, Settled, Settling};
