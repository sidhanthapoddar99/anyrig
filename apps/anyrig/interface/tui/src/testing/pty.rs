//! A real terminal with a program in it, as a person has it in front of them.

use std::{
    fs::File,
    io::{Read, Write},
    os::fd::OwnedFd,
    process::{Child, Command, ExitStatus},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{Mode, OFlags, open},
    io::{FdFlags, fcntl_setfd},
    process::{Pid, Signal, kill_process},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{LocalModes, Termios, Winsize, tcgetattr, tcsetwinsize},
};

/// How long something may take before the test gives up. It is long, because the computer may be busy.
const MOST: Duration = Duration::from_secs(15);

/// How often the reader looks whether the window is closed.
const LOOK: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 50_000_000,
};

/// Makes the terminal its own, as a terminal program does for a shell, and becomes the program.
const LAUNCH: &str = "import fcntl, os, sys, termios
os.setsid()
fcntl.ioctl(0, termios.TIOCSCTTY, 0)
os.execvp(sys.argv[1], sys.argv[1:])";

#[derive(Default)]
struct Seen {
    text: Mutex<Vec<u8>>,
    more: Condvar,
    /// The window was closed, so nobody reads any more.
    is_closed: AtomicBool,
}

pub(crate) struct Pty {
    /// The side of the window. Without it the window is closed.
    window: Option<OwnedFd>,
    /// The side of the program, held open so that its modes can be asked for after the end.
    line: Option<OwnedFd>,
    before: Termios,
    program: Child,
    seen: Arc<Seen>,
}

impl Pty {
    /// Starts the command in a window of its own. `reads` is false for a window that takes no output.
    pub(crate) fn start(command: &Command, (width, height): (u16, u16), reads: bool) -> Self {
        // Another test must not start its program before this window is kept from it. A program that holds
        // the window would never see it close.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let window = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a terminal");
        fcntl_setfd(&window, FdFlags::CLOEXEC).expect("kept from the program");
        grantpt(&window).expect("granted");
        unlockpt(&window).expect("unlocked");
        let name = ptsname(&window, Vec::new()).expect("a name");
        let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
        let line = open(name, flags, Mode::empty()).expect("its other side");
        let size = Winsize {
            ws_col: width,
            ws_row: height,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        tcsetwinsize(&line, size).expect("a size");
        let before = tcgetattr(&line).expect("its modes");
        let same = || line.try_clone().expect("another handle");
        let mut python = Command::new("python3");
        python
            .args(["-I", "-S", "-c", LAUNCH])
            .arg(command.get_program())
            .args(command.get_args())
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .env_remove("NO_COLOR")
            .stdin(same())
            .stdout(same())
            .stderr(same());
        if let Some(folder) = command.get_current_dir() {
            python.current_dir(folder);
        }
        for (name, value) in command.get_envs() {
            match value {
                Some(value) => python.env(name, value),
                None => python.env_remove(name),
            };
        }
        let program = python.spawn().unwrap_or_else(|e| {
            panic!("The terminal tests need python3, and it cannot be started: {e}. Install it, and run them again.")
        });
        let seen = Arc::new(Seen::default());
        if reads {
            let (mut from, to) = (
                File::from(window.try_clone().expect("a handle")),
                seen.clone(),
            );
            thread::spawn(move || {
                let mut part = [0; 4096];
                while !to.is_closed.load(Ordering::SeqCst) {
                    let mut wait = [PollFd::new(&from, PollFlags::IN)];
                    if poll(&mut wait, Some(&LOOK)).unwrap_or(0) == 0 {
                        continue;
                    }
                    let Ok(count @ 1..) = from.read(&mut part) else {
                        return;
                    };
                    lock(&to).extend_from_slice(&part[..count]);
                    to.more.notify_all();
                }
            });
        }
        Self {
            window: Some(window),
            line: Some(line),
            before,
            program,
            seen,
        }
    }

    pub(crate) fn write(&self, keys: &str) {
        let window = self.window.as_ref().expect("an open window");
        let mut window = File::from(window.try_clone().expect("a handle"));
        window.write_all(keys.as_bytes()).expect("typed");
    }

    /// Everything that came out so far.
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&lock(&self.seen)).into_owned()
    }

    /// How much came out so far, as a place to look from.
    #[allow(
        dead_code,
        reason = "one of the two programs with this file does not need it"
    )]
    pub(crate) fn now(&self) -> usize {
        lock(&self.seen).len()
    }

    /// Waits until these words come out after `from`, and gives the place behind them.
    #[track_caller]
    pub(crate) fn wait_for(&self, words: &str, from: usize) -> usize {
        let end = Instant::now() + MOST;
        let mut text = lock(&self.seen);
        loop {
            let mut parts = text[from..].windows(words.len());
            if let Some(at) = parts.position(|part| part == words.as_bytes()) {
                return from + at + words.len();
            }
            let left = end.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "{words:?} never came. This did:\n{}",
                String::from_utf8_lossy(&text[from..]).escape_debug()
            );
            let waited = self.seen.more.wait_timeout(text, left);
            text = waited.expect("no other failure").0;
        }
    }

    #[allow(
        dead_code,
        reason = "one of the two programs with this file does not need it"
    )]
    pub(crate) fn resize(&self, (width, height): (u16, u16)) {
        let size = Winsize {
            ws_col: width,
            ws_row: height,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let window = self.window.as_ref().expect("an open window");
        tcsetwinsize(window, size).expect("a size");
    }

    /// Whether a program reads single keys now, and the terminal does not write them back.
    pub(crate) fn is_raw(&self) -> bool {
        let modes = self.modes().local_modes;
        !modes.intersects(LocalModes::ICANON | LocalModes::ECHO)
    }

    fn modes(&self) -> Termios {
        tcgetattr(self.line.as_ref().expect("an open line")).expect("its modes")
    }

    pub(crate) fn signal(&self, signal: Signal) {
        let id = i32::try_from(self.program.id()).expect("an ID");
        kill_process(Pid::from_raw(id).expect("an ID"), signal).expect("told");
    }

    #[allow(
        dead_code,
        reason = "one of the two programs with this file does not need it"
    )]
    /// Closes the window, as a person does with the program still in it.
    pub(crate) fn close(&mut self) {
        self.seen.is_closed.store(true, Ordering::SeqCst);
        self.window = None;
        self.line = None;
    }

    #[track_caller]
    pub(crate) fn ended(&mut self) -> ExitStatus {
        let end = Instant::now() + MOST;
        loop {
            if let Some(status) = self.program.try_wait().expect("asked") {
                return status;
            }
            assert!(
                Instant::now() < end,
                "it never ended:\n{}",
                self.text().escape_debug()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Checks that everything is as it was, and gives what was written after the screen was left.
    #[track_caller]
    pub(crate) fn given_back(&self) -> String {
        // A Mac takes the terminal away from everybody once its program has ended, and nobody can ask for its modes.
        if cfg!(target_os = "linux") {
            let (now, before) = (self.modes(), &self.before);
            assert_eq!(now.local_modes, before.local_modes);
            assert_eq!(now.input_modes, before.input_modes);
            assert_eq!(now.output_modes, before.output_modes);
        }
        // What the program wrote may still be on its way through the reader.
        let left = self.wait_for("\x1b[?1049l", 0);
        self.wait_for("\x1b[?25h", left);
        let text = self.text();
        for mode in ["1049", "2004", "1000", "1002", "1003", "1006"] {
            let (on, off) = (format!("\x1b[?{mode}h"), format!("\x1b[?{mode}l"));
            assert!(text.rfind(&off) > text.rfind(&on), "{mode} is still on");
        }
        text[left..].to_owned()
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

fn lock(seen: &Seen) -> MutexGuard<'_, Vec<u8>> {
    seen.text.lock().expect("no other failure")
}
