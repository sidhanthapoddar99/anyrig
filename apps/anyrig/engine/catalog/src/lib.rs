//! Every type of every provider with its price, its history, and where to run a job.
//!
//! It keeps what the providers said and asks none of them. Whoever asks hands each answer over. No price from
//! here starts anything: a start takes its price from the provider, because a list may be a day old.

pub mod choosing;
pub mod history;
pub mod lists;
pub mod need;
pub mod regions;
