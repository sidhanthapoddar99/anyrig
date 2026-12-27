//! The engine over Google Colab, as a stand-in on this computer answers for it. No ssh reaches a session, a program
//! inside ends it, and Google can take it away or close the account. Its sessions look into `/proc`, so a Mac cannot
//! play one.
#![cfg(target_os = "linux")]

mod crashes;
mod life;
mod refusals;
mod rig;
