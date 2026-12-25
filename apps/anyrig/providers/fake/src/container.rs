//! A rented container behind one door. Its first process is the one that anyrig sends, and it runs for real, over
//! the server's own files. The provider's two calls from inside are small texts that read and write there.

use std::{
    fs,
    os::unix::process::CommandExt,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use anyrig_provider_contract::Inside as Calls;
use jiff::Timestamp;
use rustix::process::{Pid, Signal, getpgid, kill_process_group};

use crate::{doors::OWNER, inside::Inside};

/// The variable with the folder of its files, for the two calls. The process is found again by it too.
const ROOT: &str = "FAKE_ROOT";
const PROGRAMS: &str = "container";
const BOOT: &str = "container-boot";
const PROCESS: &str = "container-process";
const LOG: &str = "container-log";
/// Written once ssh would be open.
const OPENED: &str = "root/opened";
/// While it is there, the provider takes no call from inside.
const REFUSES: &str = "root/refuses";
const ASKED: &str = "root/asked";
const END: &str = "root/etc/anyrig/end";
/// How long a boot may take, in real time.
const PATIENCE: Duration = Duration::from_secs(20);

pub(crate) const CALLS: Calls = Calls {
    test: "[ -d \"$FAKE_ROOT\" ] && [ ! -e \"$FAKE_ROOT/refuses\" ]",
    end: "echo end >>\"$FAKE_ROOT/asked\"
[ ! -e \"$FAKE_ROOT/refuses\" ] && : >\"$FAKE_ROOT/off\"",
};

impl Inside<'_> {
    /// Boots a new container with the text that came with its start. Gives the one key that opens it, or nothing when
    /// it never opened ssh.
    pub(crate) fn boot_container(&self, text: &str, refuses: bool) -> Option<String> {
        self.make_files();
        for folder in [PROGRAMS, "root/etc/ssl/certs", "root/run", "root/root"] {
            fs::create_dir_all(self.0.join(folder)).expect("a folder of the container");
        }
        let write = |name: &str, text: &str| {
            fs::write(self.0.join(name), text).expect("written");
        };
        write("root/etc/ssl/certs/ca-certificates.crt", "");
        write(BOOT, text);
        if refuses {
            write(REFUSES, "");
        }
        let server = self.0.display();
        let owner = self.0.with_file_name(OWNER);
        let owner = fs::read_to_string(owner).expect("a test holds the doors");
        self.programs(
            PROGRAMS,
            &[
                ("date", include_str!("system/date")),
                ("curl", include_str!("system/nothing")),
                ("apt-get", include_str!("system/nothing")),
                ("sync", include_str!("system/nothing")),
                ("sshd", &format!("#!/bin/sh\n: >'{server}/{OPENED}'\n")),
                // It looks often, so that a test waits for less. Without its server or its test it is over.
                (
                    "sleep",
                    &format!(
                        "#!/bin/sh\n[ -e '{server}/{BOOT}' ] && kill -0 {owner} || kill -9 \"$PPID\"\nexec \
                         /bin/sleep 0.05\n"
                    ),
                ),
            ],
        );
        self.start_container();
        self.wait_for_ssh()
            .then(|| fs::read_to_string(self.0.join("root/root/.ssh/authorized_keys")))
            .and_then(Result::ok)
            .map(|keys| keys.trim().to_owned())
    }

    /// Starts its first process with the words of its start, as the provider does each time.
    pub(crate) fn start_container(&self) {
        let _ = fs::remove_file(self.0.join(OPENED));
        let text = fs::read_to_string(self.0.join(BOOT)).expect("it was made");
        // In one step, because the folder of a test can have such a word in its own name.
        let root = self.0.join("root").display().to_string();
        let text = ["etc", "run", "root"].iter().fold(text, |text, name| {
            text.replace(&format!("/{name}/"), &format!("\0{name}/"))
        });
        let text = text.replace('\0', &format!("{root}/"));
        let path = format!("PATH={}:", self.0.join(PROGRAMS).display());
        let text = text.replacen("PATH=", &path, 1);
        // Another shell starts it and ends at once, so it is no child of the test that nobody waits for.
        let start =
            "\"$@\" >>\"$0/container-log\" 2>&1 </dev/null & echo $! >\"$0/container-process\"";
        let mut sh = Command::new("sh");
        sh.args(["-c", start]).arg(self.0).args(["sh", "-c", &text]);
        sh.env(ROOT, root).process_group(0);
        assert!(sh.status().expect("sh starts").success());
    }

    /// False when it says that it ends in place of that.
    fn wait_for_ssh(&self) -> bool {
        let began = Instant::now();
        while began.elapsed() < PATIENCE {
            if self.0.join(OPENED).exists() {
                return true;
            }
            let log = fs::read_to_string(self.0.join(LOG)).unwrap_or_default();
            if log.contains("this server ends now") {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    /// Its first process, while it lives.
    fn process(&self) -> Option<Pid> {
        let number = fs::read_to_string(self.0.join(PROCESS)).ok()?;
        let number = number.trim();
        let its = fs::read(Path::new("/proc").join(number).join("environ")).ok()?;
        let mark = format!("{ROOT}={}", self.0.join("root").display());
        let is_ours = its.split(|byte| *byte == 0).any(|it| it == mark.as_bytes());
        Pid::from_raw(number.parse().ok()?).filter(|_| is_ours)
    }

    /// Ends its first process, and with it everything that goes on in there.
    pub(crate) fn stop_container(&self) {
        let Some(group) = self.process().and_then(|its| getpgid(Some(its)).ok()) else {
            return;
        };
        let began = Instant::now();
        // What it left behind could write into the files of the next server at this door.
        while kill_process_group(group, Signal::KILL).is_ok() && began.elapsed() < PATIENCE {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(self.process().is_none(), "it goes on");
    }

    pub(crate) fn is_container(&self) -> bool {
        self.0.join(BOOT).exists()
    }

    pub(crate) fn can_call(&self) -> bool {
        self.process().is_some() && !self.0.join(REFUSES).exists()
    }

    /// When it ends itself by its call. Nothing while the call would not be taken.
    pub(crate) fn called_end(&self) -> Option<Timestamp> {
        let end = fs::read_to_string(self.0.join(END)).ok()?;
        let end = end.trim().parse().ok()?;
        Timestamp::from_second(end).ok().filter(|_| self.can_call())
    }

    /// From now on the provider takes no call from inside, or takes them again.
    pub(crate) fn refuse_calls(&self, refuses: bool) {
        let file = self.0.join(REFUSES);
        if refuses {
            fs::write(file, "").expect("written");
        } else {
            let _ = fs::remove_file(file);
        }
    }

    /// How often it has asked for its end.
    pub(crate) fn times_asked(&self) -> usize {
        let asked = fs::read_to_string(self.0.join(ASKED)).unwrap_or_default();
        asked.lines().count()
    }
}
