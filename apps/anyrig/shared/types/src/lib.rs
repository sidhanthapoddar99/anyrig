//! The words every part of anyrig shares: IDs, money, servers, records, causes and the shape of a JSON
//! answer. Nothing here reads a file, the clock or the network, so every crate may use it.

pub mod answer;
pub mod cause;
pub mod gpu;
pub mod id;
pub mod kept;
pub mod look;
pub mod money;
pub mod own;
pub mod record;
pub mod sample;
pub mod server;
pub mod specs;
pub mod started_for;
pub mod units;
pub mod used;
pub mod words;
