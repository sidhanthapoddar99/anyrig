//! Work on a server through the system's own `ssh` and `sshd`. The server is this computer, as this same
//! user, with keys and a config that live in the test's own folder.

mod connections;
mod containers;
mod copies;
mod ends;
mod gone;
mod host_keys;
#[cfg(target_os = "linux")]
mod limits;
mod refusals;
mod rented;
mod rig;
mod runs;
#[cfg(target_os = "linux")]
mod samples;
mod server;
mod stops;

use server::{IS_LINKED, IS_OWN};
