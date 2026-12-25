//! An interpreter for each run of code, from its start to its removal, because Python in one kernel does one
//! thing at a time.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyrig_base::random;
use anyrig_provider_contract::{Failure, FailureKind, link::Outcome};
use jiff::Timestamp;
use tokio::time::{Instant, timeout};

use super::{
    files,
    follow::{Ids, follow},
    interpreter::{self, Other},
    message,
    session::Session,
    socket::Socket,
};

/// A new session took up to 39 seconds for its first kernel, as people report.
const FIRST: Duration = Duration::from_secs(90);
/// Once a kernel has answered, the session is awake, and a longer silence is a broken connection.
const LATER: Duration = Duration::from_secs(20);
/// An interrupt within this time after somebody stopped waiting for a run is meant for that run.
const JUST_NOW: Duration = Duration::from_secs(10);
/// For everything that only tidies up. The code does not wait longer for it.
const TIDYING: Duration = Duration::from_secs(10);
const NOTE: &str = include_str!("note.py");

/// The kernels that this link made and that still exist.
#[derive(Default)]
pub(super) struct Kernels {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    count: u64,
    runs: HashMap<u64, Run>,
    /// Kernels whose run is over and that nobody removed yet, such as after a cut connection.
    left: Vec<String>,
    /// Runs that nobody waits for any more although they had not ended, such as after a time limit, each with its
    /// kernel when it had one.
    abandoned: Vec<(Instant, Option<String>)>,
    is_awake: bool,
    /// The kernels of an anyrig that was killed are looked for once.
    has_looked: bool,
}

#[derive(Default)]
struct Run {
    kernel: Option<String>,
    /// The kernel said that it runs the code. An interrupt before that would hit nothing.
    has_begun: bool,
    is_stopped: bool,
}

impl Kernels {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) async fn run(
        &self,
        session: &Session,
        code: &str,
        out: &mut (dyn for<'a> FnMut(&'a [u8]) + Send),
    ) -> Result<Outcome, Failure> {
        // What was cut off may still run, and two at once could undo each other's work.
        let _ = timeout(TIDYING, self.remove_left(session)).await;
        let mut run = Own::begin(self);
        let result = self.follow_to_end(session, &run, code, out).await;
        run.has_returned = true;
        result
    }

    async fn follow_to_end(
        &self,
        session: &Session,
        run: &Own<'_>,
        code: &str,
        out: &mut (dyn for<'a> FnMut(&'a [u8]) + Send),
    ) -> Result<Outcome, Failure> {
        let patience = if self.state().is_awake { LATER } else { FIRST };
        let until = Instant::now() + patience;
        let started = interpreter::start(session, until, || run.is_stopped()).await;
        let Some(kernel) = started.map_err(never_ran)? else {
            return Ok(interrupted());
        };
        run.with(|run| run.kernel = Some(kernel.clone()));
        let own = uuid()?;
        let socket = Socket::open(session, &kernel, &own, until, || run.is_stopped()).await;
        let Some(mut socket) = socket.map_err(never_ran)? else {
            run.finish(session).await;
            return Ok(interrupted());
        };
        let ids = Ids {
            code: uuid()?,
            note: uuid()?,
        };
        let now = Timestamp::now();
        let note = NOTE.replace("KERNEL", &kernel);
        let note = message::execute(&ids.note, &own, now, &note, false);
        socket.send(note).await.map_err(never_ran)?;
        // From here on the code may run, whatever goes wrong.
        let request = message::execute(&ids.code, &own, now, code, true);
        socket.send(request).await?;
        let mut noted = String::new();
        let outcome = follow(session, run, &mut socket, &ids, &mut noted, out).await?;
        self.state().is_awake = true;
        socket.close().await;
        run.finish(session).await;
        let _ = timeout(TIDYING, self.remove_strange(session, &noted)).await;
        Ok(outcome)
    }

    /// Stops the runs that somebody has just stopped waiting for, and leaves the others alone, because other
    /// callers wait for those. Without such a run it interrupts everything that this link runs, and what has not
    /// begun yet is stopped as soon as it does.
    pub(super) async fn interrupt(&self, session: &Session) -> Result<(), Failure> {
        let abandoned = std::mem::take(&mut self.state().abandoned);
        let abandoned = abandoned
            .into_iter()
            .filter(|(since, _)| since.elapsed() < JUST_NOW);
        let abandoned: Vec<_> = abandoned.map(|(_, kernel)| kernel).collect();
        if !abandoned.is_empty() {
            let mut result = Ok(());
            for kernel in abandoned.into_iter().flatten() {
                if interpreter::remove(session, &kernel).await {
                    self.state().left.retain(|one| *one != kernel);
                } else {
                    result = result.and(interpreter::interrupt(session, &kernel).await);
                }
            }
            return result;
        }
        let running: Vec<_> = {
            let mut state = self.state();
            let runs = state.runs.values_mut();
            runs.filter_map(|run| {
                run.is_stopped = true;
                run.kernel.clone().filter(|_| run.has_begun)
            })
            .collect()
        };
        // Each one is tried, also when another one could not be stopped.
        let mut result = Ok(());
        for kernel in running {
            result = result.and(interpreter::interrupt(session, &kernel).await);
        }
        result
    }

    /// Removes what earlier runs left. A kernel stays in the list until it is certainly gone.
    async fn remove_left(&self, session: &Session) {
        let left = self.state().left.clone();
        for kernel in left {
            if interpreter::remove(session, &kernel).await {
                self.state().left.retain(|one| *one != kernel);
            }
        }
    }

    /// Removes the kernels of an anyrig that was killed. `noted` is the folder with their IDs and then the IDs. One
    /// that somebody is connected to belongs to an anyrig that is at work.
    async fn remove_strange(&self, session: &Session, noted: &str) {
        let mut lines = noted.lines();
        let Some(folder) = lines.next() else {
            return;
        };
        if std::mem::replace(&mut self.state().has_looked, true) {
            return;
        }
        for kernel in lines.filter(|line| interpreter::is_id(line)) {
            if self.is_ours(kernel) {
                continue;
            }
            let is_gone = match interpreter::look(session, kernel).await {
                Other::InUse => false,
                Other::Gone => true,
                Other::Alone => interpreter::remove(session, kernel).await,
            };
            if is_gone {
                // The next one that looks does it when this fails.
                let _ = files::remove(session, &format!("{folder}/{kernel}")).await;
            }
        }
    }

    fn is_ours(&self, kernel: &str) -> bool {
        let state = self.state();
        let mut runs = state.runs.values();
        runs.any(|run| run.kernel.as_deref() == Some(kernel))
            || state.left.iter().any(|left| left == kernel)
    }
}

/// One run in the list. However it ends, also when nobody waits for it any more, its kernel is remembered until
/// it is removed.
pub(super) struct Own<'a> {
    kernels: &'a Kernels,
    key: u64,
    /// The caller has its answer. Without that, the caller went away first.
    has_returned: bool,
}

impl<'a> Own<'a> {
    fn begin(kernels: &'a Kernels) -> Self {
        let mut state = kernels.state();
        state.count += 1;
        let key = state.count;
        state.runs.insert(key, Run::default());
        Self {
            kernels,
            key,
            has_returned: false,
        }
    }

    fn with<T>(&self, change: impl FnOnce(&mut Run) -> T) -> T {
        change(self.kernels.state().runs.entry(self.key).or_default())
    }

    fn is_stopped(&self) -> bool {
        self.with(|run| run.is_stopped)
    }

    /// The code runs from now on. Gives the kernel when somebody wanted it stopped before.
    pub(super) fn begun(&self) -> Option<String> {
        self.with(|run| {
            run.has_begun = true;
            run.kernel.clone().filter(|_| run.is_stopped)
        })
    }

    async fn finish(&self, session: &Session) {
        let kernel = self.with(|run| run.kernel.clone());
        if let Some(kernel) = kernel
            && interpreter::remove(session, &kernel).await
        {
            self.with(|run| run.kernel = None);
        }
    }
}

impl Drop for Own<'_> {
    fn drop(&mut self) {
        let mut state = self.kernels.state();
        let run = state.runs.remove(&self.key);
        let kernel = run.and_then(|run| run.kernel);
        if !self.has_returned {
            state.abandoned.push((Instant::now(), kernel.clone()));
        }
        state.left.extend(kernel);
    }
}

/// What Python itself says when somebody interrupts it, for code that was stopped before it began.
fn interrupted() -> Outcome {
    Outcome::Raised {
        name: "KeyboardInterrupt".to_owned(),
        text: String::new(),
    }
}

/// The code was not sent yet, so the failure must not say that it may have run.
fn never_ran(failure: Failure) -> Failure {
    match failure.kind {
        FailureKind::NoAnswer => Failure {
            kind: FailureKind::Unreachable,
            message: format!("{}. No code was started", failure.message),
            ..failure
        },
        _ => failure,
    }
}

/// A random UUID, version 4, as Jupyter names its messages.
fn uuid() -> Result<String, Failure> {
    let mut bytes: [u8; 16] = random::bytes()
        .map_err(|refusal| Failure::new(FailureKind::Unreachable, refusal.message))?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    let parts = [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ];
    Ok(parts.join("-"))
}
