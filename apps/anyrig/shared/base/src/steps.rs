//! Points where a test can stop the program: a kill or a race then happens at a chosen step, and not by
//! luck. Without the `step-points` feature a point is nothing.
//!
//! A test sets `ANYRIG_STEP_FOLDER` to a folder and `ANYRIG_STEP` to the name of one point. The program
//! writes `<name>.reached` there when it arrives and waits until `<name>.go` exists. The test then kills
//! it, or lets another program go first and writes `<name>.go`.

/// Keeps the step that this program stops at away from one that it starts.
pub fn forget(command: &mut std::process::Command) {
    if cfg!(feature = "step-points") {
        command.env_remove("ANYRIG_STEP");
    }
}

/// Marks one step of a start, an extend or an end.
#[cfg(not(any(test, feature = "step-points")))]
#[inline]
pub fn reached(_name: &str) {}

/// Marks one step of a start, an extend or an end.
#[cfg(any(test, feature = "step-points"))]
pub fn reached(name: &str) {
    use std::{env, fs, path::PathBuf, thread, time::Duration};

    let Some(folder) = env::var_os("ANYRIG_STEP_FOLDER").map(PathBuf::from) else {
        return;
    };
    if env::var("ANYRIG_STEP").as_deref() != Ok(name) {
        return;
    }
    fs::write(folder.join(format!("{name}.reached")), "").expect("the step folder can be written");
    while !folder.join(format!("{name}.go")).exists() {
        thread::sleep(Duration::from_millis(2));
    }
}
