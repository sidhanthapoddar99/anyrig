//! The same work on a person's own server, which has no provider and no end, and what only such a server does.

#[cfg(target_os = "linux")]
mod cleaning;
#[path = "../access/connections.rs"]
mod connections;
#[path = "../access/copies/mod.rs"]
mod copies;
#[cfg(target_os = "linux")]
mod hostile;
#[cfg(target_os = "linux")]
mod in_use;
#[cfg(target_os = "linux")]
#[path = "../access/limits.rs"]
mod limits;
#[cfg(target_os = "linux")]
mod macs;
#[path = "../access/rig.rs"]
mod rig;
#[path = "../access/runs.rs"]
mod runs;
#[cfg(target_os = "linux")]
#[path = "../access/samples.rs"]
mod samples;
mod server;
#[cfg(target_os = "linux")]
mod stopping;
#[path = "../access/stops.rs"]
mod stops;

use server::{IS_LINKED, IS_OWN};
