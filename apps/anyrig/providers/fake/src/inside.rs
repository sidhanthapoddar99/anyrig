//! What is inside one of the fake's servers: its own `/etc`, a small systemd, and the timer that turns it off.
//!
//! The scripts that anyrig sends run for real, with these files in the place of the system's. The programs that
//! could turn off the computer of the test are replaced by ones that write a file.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyrig_base::files;
use jiff::Timestamp;
use serde_json::Value;

use crate::Trouble;

/// The server's own files.
const ROOT: &str = "root";
/// Its programs, for everybody on it.
const SYSTEM: &str = "system";
/// Those that only a script of root finds.
const AS_ROOT: &str = "as-root";
const HOST_KEY: &str = "root/etc/ssh/ssh_host_ed25519_key";
/// In the folder of all doors: the time in the cloud, in seconds.
pub(crate) const NOW: &str = "now";

/// The inside of the server behind one door.
pub(crate) struct Inside<'a>(pub(crate) &'a Path);

impl Inside<'_> {
    /// Where a login looks for programs, after those of the test.
    pub(crate) fn path(&self) -> String {
        format!("{}/{SYSTEM}:/usr/local/bin:/usr/bin:/bin", self.0.display())
    }

    pub(crate) fn host_key(&self) -> PathBuf {
        self.0.join(HOST_KEY)
    }

    /// Boots a new server with the cloud-config that came with its start, and gives the one key that opens it.
    pub(crate) fn boot(&self, config: &str, trouble: Option<Trouble>) -> String {
        self.make_files();
        let text = config
            .strip_prefix("#cloud-config\n")
            .expect("a cloud-config");
        let config: Value = serde_json::from_str(text).expect("it is JSON too");
        let word = |value: &Value| value.as_str().expect("a text").to_owned();
        let host_key = word(&config["ssh_keys"]["ed25519_private"]);
        files::write_private(&self.host_key(), host_key.as_bytes()).expect("written");
        files::write_private(
            &self.0.join("boot"),
            config["bootcmd"].to_string().as_bytes(),
        )
        .expect("written");
        match trouble {
            Some(Trouble::BootFails { calls }) => self.set_fuse("fails", calls),
            Some(Trouble::BootDies { calls }) => self.set_fuse("dies", calls),
            _ => {}
        }
        if trouble != Some(Trouble::NoTimer) {
            self.run_boot_commands();
        }
        word(&config["ssh_authorized_keys"][0])
    }

    /// After this many calls of a program, the next script of root dies or fails.
    pub(crate) fn set_fuse(&self, how: &str, calls: u32) {
        fs::write(self.0.join("root/fuse"), format!("{how} {calls}\n")).expect("written");
    }

    /// Turns it off and on again. What was only started is forgotten, and what is enabled is started.
    pub(crate) fn reboot(&self) {
        let (active, wants) = (
            self.0.join("root/active"),
            self.0.join("root/etc/systemd/system/timers.target.wants"),
        );
        let _ = fs::remove_file(self.0.join("root/fuse"));
        for one in fs::read_dir(&active).expect("read").flatten() {
            fs::remove_file(one.path()).expect("removed");
        }
        // What is in /run is gone after a reboot.
        let there = self.0.join("root/run/systemd/system");
        let _ = fs::remove_dir_all(&there);
        fs::create_dir_all(&there).expect("made");
        let _ = fs::remove_dir_all(self.0.join("root/loaded"));
        fs::create_dir(self.0.join("root/loaded")).expect("made");
        for one in fs::read_dir(wants).expect("read").flatten() {
            if one.path().exists() {
                fs::copy(one.path(), self.0.join("root/loaded").join(one.file_name()))
                    .expect("copied");
                fs::write(active.join(one.file_name()), "").expect("written");
            }
        }
        self.run_boot_commands();
    }

    fn run_boot_commands(&self) {
        let text = fs::read(self.0.join("boot")).expect("it has booted before");
        let commands: Value = serde_json::from_slice(&text).expect("JSON");
        for command in commands.as_array().into_iter().flatten() {
            let words = command.as_array().expect("its words");
            let mut sudo = Command::new(self.0.join(SYSTEM).join("sudo"));
            sudo.arg("-n")
                .args(words.iter().map(|word| word.as_str().expect("a text")))
                // Nothing that a script calls by mistake reaches the system's own services.
                .env_clear()
                .env("PATH", self.path())
                .env("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nonexistent");
            let done = sudo.output().expect("sh starts");
            let said = [done.stdout, done.stderr].concat();
            files::write_private(&self.0.join("boot.log"), &said).expect("written");
        }
    }

    pub(crate) fn make_files(&self) {
        for folder in [
            SYSTEM,
            AS_ROOT,
            "root/etc/ssh",
            "root/etc/systemd/system/timers.target.wants",
            "root/run/systemd/system",
            "root/loaded",
            "root/active",
        ] {
            fs::create_dir_all(self.0.join(folder)).expect("a folder of the server");
        }
        let nothing = include_str!("system/nothing");
        let fused = include_str!("system/fused");
        self.programs(
            SYSTEM,
            &[
                ("sudo", include_str!("system/sudo")),
                ("systemctl", include_str!("system/systemctl")),
                ("busctl", include_str!("system/busctl")),
                ("id", include_str!("system/id")),
                ("date", include_str!("system/date-of-a-user")),
                ("docker", include_str!("system/docker")),
                ("poweroff", nothing),
                ("shutdown", nothing),
                ("reboot", nothing),
                ("halt", nothing),
            ],
        );
        self.programs(
            AS_ROOT,
            &[
                ("date", include_str!("system/date")),
                ("sleep", include_str!("system/sleep")),
                ("sync", fused),
                ("systemctl", fused),
                ("cat", fused),
                ("chmod", fused),
                ("mkdir", fused),
                ("mv", fused),
                ("rm", fused),
            ],
        );
    }

    /// Puts programs with these texts into this folder of the server.
    pub(crate) fn programs(&self, folder: &str, all: &[(&str, &str)]) {
        let folder = self.0.join(folder);
        let server = self.0.to_str().expect("a plain path");
        for (name, text) in all {
            let text = text.replace("@SERVER@", server);
            fs::write(folder.join(format!("{name}.text")), text).expect("written");
        }
        // Another program writes the ones that run. While this one, with all its tests, had such a file open, a
        // test beside it could start a program that holds it open too, and then nobody could run it.
        let copy = "for f in \"$1\"/*.text; do
              cat \"$f\" >\"${f%.text}\" && chmod 700 \"${f%.text}\" || exit 1
            done";
        let mut sh = Command::new("sh");
        sh.args(["-c", copy, "sh"]).arg(folder);
        assert!(sh.status().expect("sh starts").success());
    }

    /// Whether something in it has turned it off.
    pub(crate) fn is_off(&self) -> bool {
        self.0.join(ROOT).join("off").exists()
    }

    pub(crate) fn turn_off(&self) {
        fs::write(self.0.join(ROOT).join("off"), "").expect("written");
    }

    /// The first moment at which one of its timers turns it off.
    pub(crate) fn end(&self) -> Option<Timestamp> {
        let active = fs::read_dir(self.0.join("root/active")).ok()?;
        let end = |unit: fs::DirEntry| {
            let loaded = self.0.join("root/loaded").join(unit.file_name());
            let text = fs::read_to_string(loaded).ok()?;
            let line = text
                .lines()
                .find_map(|line| line.strip_prefix("OnCalendar="))?;
            let at = line.strip_suffix(" UTC")?.replace(' ', "T");
            format!("{at}Z").parse().ok()
        };
        active.flatten().filter_map(end).min()
    }

    /// Somebody stops every timer in it.
    pub(crate) fn stop_timers(&self) {
        for one in fs::read_dir(self.0.join("root/active"))
            .into_iter()
            .flatten()
            .flatten()
        {
            fs::remove_file(one.path()).expect("removed");
        }
    }

    /// Its clock is wrong by this many seconds from now on.
    pub(crate) fn set_clock_off(&self, seconds: i64) {
        fs::write(self.0.join("root/clock-off"), seconds.to_string()).expect("written");
    }
}
