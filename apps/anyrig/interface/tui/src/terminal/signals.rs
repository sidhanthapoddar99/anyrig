//! What the system tells the program: to end, or that it goes on after a pause.

use std::{io, thread, time::Duration};

use crossterm::terminal::disable_raw_mode;
use signal_hook::{
    consts::{SIGCONT, SIGHUP, SIGINT, SIGTERM, SIGTSTP},
    iterator::Signals,
    low_level,
};

use super::give_back;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Told {
    End,
    /// Somebody else may have had the terminal meanwhile.
    GoOn,
}

/// How long the screen may take to end by itself. It can hang in a write to a terminal that takes nothing.
const MOST: Duration = Duration::from_secs(2);

/// How long the last words to the terminal may take.
const LAST: Duration = Duration::from_millis(500);

/// Listens from now on. `tell` hears each one, on a thread of its own.
pub(crate) fn listen(tell: impl Fn(Told) + Send + 'static) -> io::Result<()> {
    let mut signals = Signals::new([SIGTERM, SIGHUP, SIGINT, SIGCONT])?;
    thread::Builder::new()
        .name("anyrig-tui-signals".to_owned())
        .spawn(move || {
            for signal in signals.forever() {
                if signal == SIGCONT {
                    tell(Told::GoOn);
                    continue;
                }
                tell(Told::End);
                thread::sleep(MOST);
                // Still here, so nobody else gives the terminal back. The keys come first, because that
                // writes nothing. The rest may never end when the terminal takes nothing.
                let _ = disable_raw_mode();
                let _ = thread::Builder::new().spawn(give_back);
                thread::sleep(LAST);
                low_level::exit(128 + signal);
            }
        })
        .map(drop)
}

/// Stops the program as Ctrl+Z does, and comes back when the shell lets it go on. Where no shell could do
/// that, the system ignores it and this comes back at once.
pub(super) fn pause() -> io::Result<()> {
    low_level::raise(SIGTSTP)
}
