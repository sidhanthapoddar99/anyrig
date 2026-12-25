//! The words every part of anyrig shares: IDs, money, servers, records, causes and the shape of a JSON
//! answer. Nothing here reads a file, the clock or the network, so every crate may use it.

pub mod answer;
pub mod cause;
pub mod id;
pub mod look;
pub mod money;
pub mod record;
pub mod server;
pub mod specs;
pub mod used;
pub mod words;
