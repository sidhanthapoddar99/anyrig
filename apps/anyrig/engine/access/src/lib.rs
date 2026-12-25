//! How a person and a program reach a server, rented or their own: its keys, the one open connection, a shell,
//! and a command with what it prints.
//!
//! Where the provider's servers answer ssh, all of it goes through the system's own `ssh`. For each server it
//! gets a config of anyrig's own, with one key and one known host, and it never looks at the person's own ssh
//! settings. So nothing there can send a connection elsewhere, and nothing here changes them. A machine that
//! no ssh reaches is worked on over the provider's own connection, with the same scripts, see `link/`.
//!
//! Three rules hold everywhere here:
//! - The server's host key is known before the first connection. Another one is refused, and never learned. The
//!   one exception is the key that a new server makes itself, which it says over the first connection.
//! - A command begins at most once. It waits on the server for a word from here, so a connection that gives
//!   no answer can be replaced before that.
//! - What the command printed, its code and a broken connection are told apart by marks that the server
//!   sends, never by a guess from `ssh`'s own code.

mod background;
mod carry;
mod clean;
mod connection;
mod container;
mod copy;
mod counters;
mod end;
mod forward;
mod host;
mod host_key;
mod keys;
mod left;
mod link;
mod look;
mod marks;
mod notice;
mod own;
mod run;
mod samples;
mod save;
mod script;
mod serve;
mod session;
mod shell;
mod step;
mod tools;
mod way;

use std::{path::PathBuf, sync::Arc, time::Duration};

use anyrig_base::home::Home;
use anyrig_types::id::RecordId;
use jiff::SignedDuration;

pub use background::{
    Followed, Following, JobLook, Launch, Launched, Look, SaveSeen, Standing, Step, StoppedJob,
    hash_of, inside_the_folder,
};
pub use carry::{Carrier, Errand, Found, Listing, Moved, may_be_copied};
pub use clean::{Cleaned, Folder, Kept as KeptFolder};
pub use container::{Container, Pass};
pub use copy::{
    Fetch, LeftOut, Picked, Progress, Pulled, Pushed, Stands, Target, Why, WouldPush,
    rename_pulled, settle_copies,
};
pub use end::{boot, container_boot};
pub use forward::{Forward, Ports, free_port};
pub use host::{Entry, Host, Route};
pub use left::{Remains, StopRun, leave_run};
pub use look::{Load, Looker};
pub use own::{check::Checkup, scan::first_look};
pub use run::{Ends, NotRun, Ran, Wanted, settle_runs};
pub use samples::Sampling;
pub use save::{
    Gate, Opened, PIECE, Restored, SAYS_ENDED, SavePlace, Saver, Wire, object, open_save,
};
pub use serve::{Docker, Reach, serves, serves_image};
pub use tools::check as check_tools;
pub use way::{Known, Login, Own, not_confirmed};

/// How long each step may take.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// For a new server, from the provider's answer until ssh works on it.
    pub boot: SignedDuration,
    /// Between two tries of that.
    pub pause: SignedDuration,
    /// For a new connection, until the login has worked.
    pub connect: Duration,
    /// For a connection that is open already, until it has taken a command. Then it counts as dead, and a
    /// new one takes its place.
    pub answer: Duration,
    /// For a command that was interrupted, until it is told to end, and then once more until it is killed.
    pub stop: Duration,
    /// For all the looks at every process of a server together, on top of what ending a command takes by the clock. Among a
    /// thousand processes one look takes a tenth of a second, and ending a command takes about a dozen. A server with
    /// far too much to do has more processes and little time for the look, and a person who is told that it gave no
    /// answer would not know that it was just ending the command. Nobody has to wait for it: a second word gives up.
    pub looks: Duration,
    /// For a script on a machine without ssh, until it is given up while no call to it gets through. A connection of
    /// ssh is one, and the script goes with it. Here each call is one of its own, and the script waits.
    pub lost: Duration,
    /// For one question to a machine without ssh. The first one there can wait for half a minute, because the
    /// interpreter of a new machine is slow to come.
    pub question: Duration,
}

/// The limits for everybody but a test.
pub const LIMITS: Limits = Limits {
    boot: SignedDuration::from_mins(5),
    pause: SignedDuration::from_secs(5),
    connect: Duration::from_secs(15),
    answer: Duration::from_secs(5),
    stop: Duration::from_secs(5),
    // Together with the rest a silent server is given up after a minute, as its connection is.
    looks: Duration::from_secs(30),
    lost: Duration::from_mins(2),
    question: Duration::from_secs(90),
};

/// The way to one server. It checks nothing about the server itself: that is for [`Host`], or for the start
/// that is just making it.
#[derive(Clone, Debug)]
pub struct Access {
    server: RecordId,
    /// The folder with its keys. `ssh` works in it, so that every path it gets is short. The path of a
    /// connection's socket may not be longer than about 100 bytes, and a home can be deeper than that.
    folder: PathBuf,
    limits: Limits,
    way: Way,
    /// What a machine without ssh showed about its end when the way to it opened.
    found: Option<link::Found>,
}

/// How the scripts of anyrig get to a machine and back. There are three kinds of machine, and [`Host`] and
/// [`Access`] settle here which one it is. Whoever works on one asks nothing about that.
#[derive(Clone, Debug)]
pub(crate) enum Way {
    /// Over ssh to a rented one, by what its start wrote down.
    Rented,
    /// Over ssh to one of the person's own, by what config.toml says.
    Own(Arc<Own>),
    /// Over the provider's own connection, to a rented one that no ssh reaches.
    Link(Arc<link::Over>),
}

impl Access {
    /// The way over ssh, and the keys for it. Whether that is the way at all is for [`Access::way_to`] to say.
    pub fn new(home: &Home, server: &RecordId, limits: Limits) -> Self {
        Self {
            server: server.clone(),
            folder: home.keys(server),
            limits,
            way: Way::Rented,
            found: None,
        }
    }

    /// The way to one of the person's own servers.
    pub fn to_own(home: &Home, own: &Own, limits: Limits) -> Self {
        Self {
            way: Way::Own(Arc::new(own.clone())),
            ..Self::new(home, &own.alias, limits)
        }
    }
}
