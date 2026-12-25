//! A program that was built for tests can never leave its service behind.
//!
//! Such a program holds the fake provider. It starts the service only when a test names a file that this very
//! test keeps locked, and the service ends itself the moment that lock comes free. The system frees it when the
//! test ends in any way, so no cleaning up can be forgotten. The program that people install has none of it.

use std::{env, path::PathBuf, process, thread};

use anyrig_base::lock::Lock;

const VARIABLE: &str = "ANYRIG_TEST_TETHER";

fn file() -> Option<PathBuf> {
    env::var_os(VARIABLE).map(PathBuf::from)
}

/// Whether the service may run. In a program for people it always may.
pub(super) fn holds() -> bool {
    let is_held = |file: PathBuf| Lock::try_take(&file).is_ok_and(|lock| lock.is_none());
    !anyrig_providers::HAS_FAKE || file().is_some_and(is_held)
}

/// Ends this process, wherever it stands, once the test is over.
pub(super) fn fasten() {
    if !anyrig_providers::HAS_FAKE {
        return;
    }
    let Some(file) = file() else { process::exit(0) };
    thread::spawn(move || {
        let _over = Lock::wait(&file);
        process::exit(0);
    });
}
