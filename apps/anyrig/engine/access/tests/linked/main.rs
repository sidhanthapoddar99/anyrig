//! The same work on a machine that no ssh reaches, over the provider's own connection. Each machine is a folder of
//! the test, and the programs that anyrig sends run there for real. They look into `/proc`, as on every machine that
//! such a provider has, so a Mac cannot play one.
#![cfg(target_os = "linux")]

#[path = "../access/copies/mod.rs"]
mod copies;
mod idle;
#[path = "../access/limits.rs"]
mod limits;
mod output;
#[path = "../access/rented.rs"]
mod rented;
#[path = "../access/rig.rs"]
mod rig;
#[path = "../access/runs.rs"]
mod runs;
#[path = "../access/samples.rs"]
mod samples;
mod server;
mod stopping;
#[path = "../access/stops.rs"]
mod stops;

use server::{IS_LINKED, IS_OWN};
