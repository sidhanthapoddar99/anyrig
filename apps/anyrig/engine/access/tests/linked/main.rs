//! The same work on a machine that no ssh reaches, over the provider's own connection. Each machine is a folder of
//! the test, and the programs that anyrig sends run there for real.

#[path = "../access/copies/mod.rs"]
mod copies;
mod idle;
mod output;
#[path = "../access/rig.rs"]
#[expect(dead_code, reason = "the tests over ssh use the rest of it")]
mod rig;
#[path = "../access/runs.rs"]
mod runs;
#[path = "../access/samples.rs"]
mod samples;
#[path = "../access/stops.rs"]
mod stops;

const IS_LINKED: bool = true;
