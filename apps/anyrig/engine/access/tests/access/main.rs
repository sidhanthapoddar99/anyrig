//! Work on a server through the system's own `ssh` and `sshd`. The server is this computer, as this same
//! user, with keys and a config that live in the test's own folder.

mod connections;
mod containers;
mod copies;
mod ends;
mod host_keys;
mod refusals;
mod rig;
mod runs;
#[cfg(target_os = "linux")]
mod samples;
mod stops;

/// Whether the servers of these tests have no ssh, and anyrig works on them over the provider's own connection.
const IS_LINKED: bool = false;
