//! Runs one test of a test program in a process of its own, so that another test can stop it at a chosen
//! step, kill it there, or let something else go first.

use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Child as Process, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Set in the child. A test that is meant to be a child returns at once without it.
pub const VARIABLE: &str = "ANYRIG_CHILD";
/// Far longer than any step takes, so only a real hang ends here.
const LIMIT: Duration = Duration::from_secs(20);

/// True in a process that [`Child::start`] made.
pub fn is_child() -> bool {
    env::var_os(VARIABLE).is_some()
}

pub struct Child {
    process: Process,
    go: PathBuf,
}

impl Child {
    /// Starts the test `name` of this same test program and returns once it waits at `step`.
    pub fn start(name: &str, step: &str, folder: &Path, vars: &[(&str, &OsStr)]) -> Self {
        let reached = folder.join(format!("{step}.reached"));
        let _ = std::fs::remove_file(&reached);
        let go = folder.join(format!("{step}.go"));
        let _ = std::fs::remove_file(&go);
        let mut process = Command::new(env::current_exe().expect("the test program has a path"))
            .args(["--exact", name, "--nocapture"])
            .env(VARIABLE, "1")
            .env("ANYRIG_STEP_FOLDER", folder)
            .env("ANYRIG_STEP", step)
            .envs(vars.iter().copied())
            .stdout(Stdio::null())
            .spawn()
            .expect("the test program starts again");
        let start = Instant::now();
        while !reached.exists() {
            if let Some(status) = process.try_wait().expect("the child can be asked") {
                panic!("the child ended ({status}) and never reached {step}");
            }
            assert!(start.elapsed() < LIMIT, "the child never reached {step}");
            thread::sleep(Duration::from_millis(2));
        }
        Self { process, go }
    }

    /// Ends the child at the step, as a power cut would: nothing in it runs any more.
    pub fn kill(&mut self) {
        self.process.kill().expect("the child can be killed");
        self.process.wait().expect("the child can be waited for");
    }

    /// Lets the child go on, and says whether it ended well.
    pub fn go(mut self) -> bool {
        std::fs::write(&self.go, "").expect("the step folder can be written");
        let start = Instant::now();
        loop {
            if let Some(status) = self.process.try_wait().expect("the child can be asked") {
                return status.success();
            }
            if start.elapsed() > LIMIT {
                self.kill();
                panic!("the child went on and never ended");
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for Child {
    /// A test that fails while its child waits must not leave the child behind.
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
