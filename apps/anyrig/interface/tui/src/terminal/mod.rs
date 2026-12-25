//! Owns the terminal: takes it, and gives it back on every way out and while the program is paused.
//! Nothing else changes the terminal's modes.

mod background;
pub(crate) mod signals;

use std::{
    env,
    io::{self, BufWriter, Stdout, Write},
    mem::ManuallyDrop,
    sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    },
};

use crossterm::{
    cursor::Show,
    event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture},
    execute, queue,
    terminal::{
        BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
        disable_raw_mode, enable_raw_mode, size,
    },
};
use ratatui::{Terminal as Drawn, backend::CrosstermBackend, layout::Rect};
use rustix::termios::{LocalModes, tcgetattr};

use crate::{
    app::{App, Terminal},
    shell,
    theme::Depth,
};

/// Where frames go. A test has one of its own.
pub(crate) trait Screen {
    fn draw(&mut self, app: &App) -> io::Result<()>;
    /// Gives the terminal to the shell and stops until the shell lets the program go on.
    fn pause(&mut self) -> io::Result<()>;
    /// Takes every mode again and draws everything next time, after somebody else had the terminal.
    fn take_again(&mut self) -> io::Result<()>;
    fn mouse(&mut self, on: bool) -> io::Result<()>;
}

/// A whole frame goes out in one piece when it fits here, and it nearly always does.
const FRAME: usize = 64 * 1024;

pub(crate) struct Owned {
    /// It never drops, because it would write an error to a terminal that has closed, and that panics. The
    /// cursor and all else is given back below.
    drawn: ManuallyDrop<Drawn<CrosstermBackend<BufWriter<Stdout>>>>,
    mouse: bool,
}

/// Some thread panicked, and the terminal was given back so that its message can be read. Drawing now
/// would cover the message.
static GIVEN_BACK: AtomicBool = AtomicBool::new(false);
static HOOK: Once = Once::new();

impl Owned {
    /// Takes the terminal, and asks it for what the colours depend on. Nothing may read keys yet, because
    /// the answer comes the way keys do.
    pub(crate) fn enter() -> io::Result<(Self, Terminal)> {
        HOOK.call_once(|| {
            let before = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |panic| {
                GIVEN_BACK.store(true, Ordering::SeqCst);
                give_back();
                before(panic);
            }));
        });
        take()?;
        let out = BufWriter::with_capacity(FRAME, io::stdout());
        let drawn = Drawn::new(CrosstermBackend::new(out)).inspect_err(|_| give_back())?;
        // From here on its drop gives the terminal back.
        let owned = Self {
            drawn: ManuallyDrop::new(drawn),
            mouse: false,
        };
        let word = |name| env::var(name).unwrap_or_default();
        let no_color = env::var("NO_COLOR").ok();
        let terminal = Terminal {
            depth: Depth::of(no_color.as_deref(), &word("COLORTERM"), &word("TERM")),
            ground: background::ask(),
            size: size()?,
        };
        Ok((owned, terminal))
    }
}

/// Also after a half of it was done, so that the other half never stays behind.
fn take() -> io::Result<()> {
    enable_raw_mode()
        .and_then(|()| execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste))
        .inspect_err(|_| give_back())
}

/// Whether the terminal itself gives single keys now.
fn is_raw() -> bool {
    tcgetattr(io::stdin()).is_ok_and(|modes| {
        !modes
            .local_modes
            .intersects(LocalModes::ICANON | LocalModes::ECHO)
    })
}

/// Everything as it was before. Nothing can be done about a terminal that does not take it.
pub(crate) fn give_back() {
    let _ = execute!(
        io::stdout(),
        EndSynchronizedUpdate,
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen,
        Show
    );
    let _ = disable_raw_mode();
}

impl Drop for Owned {
    fn drop(&mut self) {
        give_back();
    }
}

impl Screen for Owned {
    fn draw(&mut self, app: &App) -> io::Result<()> {
        if GIVEN_BACK.load(Ordering::SeqCst) {
            return Err(io::Error::other("a part of the terminal UI failed"));
        }
        queue!(self.drawn.backend_mut(), BeginSynchronizedUpdate)?;
        self.drawn
            .draw(|frame| shell::draw(app, frame.buffer_mut()))?;
        execute!(self.drawn.backend_mut(), EndSynchronizedUpdate)
    }

    fn pause(&mut self) -> io::Result<()> {
        Write::flush(self.drawn.backend_mut())?;
        give_back();
        signals::pause()?;
        self.take_again()
    }

    fn take_again(&mut self) -> io::Result<()> {
        // The shell may have set modes of its own meanwhile, so what was remembered is not trusted. When
        // the keys still come one by one they stay so, because a key in between would be written back.
        if !is_raw() {
            let _ = disable_raw_mode();
        }
        take()?;
        if self.mouse {
            execute!(self.drawn.backend_mut(), EnableMouseCapture)?;
        }
        let (width, height) = size()?;
        // It draws everything the next time, and asks the terminal nothing. An answer would be read by the
        // thread that waits for keys.
        self.drawn.resize(Rect::new(0, 0, width, height))
    }

    fn mouse(&mut self, on: bool) -> io::Result<()> {
        self.mouse = on;
        if on {
            execute!(self.drawn.backend_mut(), EnableMouseCapture)
        } else {
            execute!(self.drawn.backend_mut(), DisableMouseCapture)
        }
    }
}

#[cfg(test)]
mod tests;
