//! Copying files to a server and back.
//!
//! - A copy is used only when all of it has arrived. The end of the stream proves nothing, because some
//!   `tar` programs take a stream that was cut for a whole one.
//! - What may hold secrets never goes to a server.
//! - Nothing is written, read or removed through a link, on either side.
//! - What a server sends is checked here, entry by entry, before any of it is written.

pub(crate) mod folder;
pub(crate) mod names;
mod pack;
mod pick;
pub(crate) mod place;
mod pull;
mod push;
mod records;
mod unpack;

pub use folder::Stands;
pub(crate) use folder::from_the_last;
pub use pack::Progress;
pub use pick::{LeftOut, Picked, Why};
pub use pull::{Fetch, Pulled};
pub use push::{Pushed, Target, WouldPush};
pub use records::settle_copies;
