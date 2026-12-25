//! A person's own servers behind doors on this computer. No provider knows them, so nothing starts or ends one, and
//! none has a timer inside.
//!
//! What a test needs of a person stands in the same folder: a login key, and an agent that holds it. Nothing reads
//! the keys or the agent of whoever runs the tests.

use std::{
    fs,
    ops::Deref,
    os::unix::{fs::symlink, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyrig_base::files;

use crate::doors::{self, CONFIG, Door, Doors, HOME, LOG, LOGINS, PAUSED, PROGRAMS, SILENT};

const HOST_KEY: &str = "host-key";
/// Programs of the system that must do nothing on this computer.
const HARMLESS: &str = "harmless";
/// Every call of one of them.
const CALLED: &str = "called";
/// What the scripts find in the place of `/proc`.
const PROC: &str = "proc";
/// The programs that a Mac has too.
const OF_A_MAC: &str = "of-a-mac";

/// How a server is, where it is not like this computer.
#[derive(Clone, Debug, Default)]
pub struct Setup {
    /// Lines for its `sshd`. They count before the usual ones.
    pub lines: String,
    /// It does not take the key of the person.
    pub refuses: bool,
    /// The shell of its user.
    pub shell: Option<PathBuf>,
    /// It has no `/proc`, no `setsid`, and the names of a Mac. Its programs are still those of this computer.
    pub is_a_mac: bool,
    /// Its scripts see the processes that a test has pointed out, and no others.
    pub sees: bool,
}

/// Some servers of a person, by their number.
pub struct OwnServers {
    doors: Doors,
    folder: PathBuf,
}

/// An ssh agent of its own for a test. It ends with the test.
pub struct Agent {
    pub socket: PathBuf,
    process: Child,
}

impl OwnServers {
    pub fn new(folder: &Path, count: usize) -> Self {
        let doors = Doors::open(&folder.join("own-doors"), count);
        keygen(&folder.join("login"), "ed25519");
        let all = Self {
            doors,
            folder: folder.to_owned(),
        };
        for at in 0..count {
            files::private_folder(all.door(at).folder()).expect("a folder for the door");
            all.give_host_key(at, "ed25519");
            all.door(at).make_home();
            all.make_harmless(at);
            all.set_up(at, &Setup::default());
        }
        all
    }

    /// The private key of the person.
    pub fn login(&self) -> PathBuf {
        self.folder.join("login")
    }

    /// Such as `sid@127.0.0.1:40123`.
    pub fn ssh(&self, at: usize) -> String {
        let address = self.door(at).address();
        format!("{}@{}:{}", address.user, address.host, address.port)
    }

    /// The home of the user there.
    pub fn home_of(&self, at: usize) -> PathBuf {
        self.door(at).folder().join(HOME)
    }

    /// Puts a program before the system's own one.
    pub fn program(&self, at: usize, name: &str, text: &str) {
        self.door(at).inside().programs(PROGRAMS, &[(name, text)]);
    }

    /// What its `sshd` has said so far, one line for each login and each command.
    pub fn log(&self, at: usize) -> String {
        fs::read_to_string(self.door(at).folder().join(LOG)).unwrap_or_default()
    }

    /// Whether somebody tried to turn it off or to become root there.
    pub fn was_called(&self, at: usize) -> String {
        fs::read_to_string(self.door(at).folder().join(CALLED)).unwrap_or_default()
    }

    /// The host key as `ssh` writes it, with its kind in front.
    pub fn host_key(&self, at: usize) -> String {
        let file = self.door(at).folder().join(HOST_KEY).with_extension("pub");
        let text = fs::read_to_string(file).expect("read");
        let words: Vec<_> = text.split_whitespace().take(2).collect();
        words.join(" ")
    }

    /// The host key as people compare it.
    pub fn fingerprint(&self, at: usize) -> String {
        let mut command = Command::new("ssh-keygen");
        command.args(["-l", "-E", "sha256", "-f"]);
        let said = command.arg(self.door(at).folder().join(HOST_KEY)).output();
        let said = String::from_utf8(said.expect("ssh-keygen starts").stdout).expect("text");
        let word = said.split_whitespace().nth(1);
        word.expect("a fingerprint").to_owned()
    }

    /// From the next connection on it shows a new host key, as after a new system.
    pub fn give_host_key(&self, at: usize, kind: &str) {
        let file = self.door(at).folder().join(HOST_KEY);
        for old in [file.clone(), file.with_extension("pub")] {
            let _ = fs::remove_file(old);
        }
        keygen(&file, kind);
    }

    /// From the next connection on it is like this.
    pub fn set_up(&self, at: usize, setup: &Setup) {
        let door = self.door(at);
        let folder = door.folder();
        let harmless = folder.join(HARMLESS);
        let (mut path, mut more) = (
            format!("{}:/usr/local/bin:/usr/bin:/bin", harmless.display()),
            String::new(),
        );
        if let Some(shell) = &setup.shell {
            more += &format!(" \"SHELL={}\"", shell.display());
        }
        if setup.is_a_mac {
            path = self.make_a_mac(at);
        }
        if setup.is_a_mac || setup.sees {
            more += &format!(" \"ANYRIG_TEST_PROC={}\"", folder.join(PROC).display());
        }
        let usual = door.config(&folder.join(HOST_KEY), &path, &more);
        let text = format!("LogLevel VERBOSE\n{}{usual}", setup.lines);
        let login = if setup.refuses {
            "\n".to_owned()
        } else {
            public(&self.login())
        };
        self.write(at, LOGINS, &login);
        self.write(at, CONFIG, &text);
    }

    /// Its scripts see these processes from now on, and one that is not there now can be given in the place of
    /// another. `boot` is the ID of this start of the server.
    pub fn show(&self, at: usize, processes: &[(u32, &Path)], boot: Option<&str>) {
        let proc = self.door(at).folder().join(PROC);
        let _ = fs::remove_dir_all(&proc);
        let write = |name: &str, text: &str| {
            let file = proc.join(name);
            fs::create_dir_all(file.parent().expect("a folder")).expect("made");
            fs::write(file, text).expect("written");
        };
        write("1/stat", "1 (systemd) S 0 1 1 0 -1\n");
        let its = fs::read_to_string("/proc/sys/kernel/random/boot_id");
        write(
            "sys/kernel/random/boot_id",
            boot.unwrap_or(&its.unwrap_or_default()),
        );
        for name in ["self", "uptime", "meminfo", "loadavg", "stat"] {
            symlink(Path::new("/proc").join(name), proc.join(name)).expect("a link");
        }
        for (number, folder) in processes {
            symlink(folder, proc.join(number.to_string())).expect("a link");
        }
    }

    /// What its scripts find in the place of `/proc`.
    pub fn proc(&self, at: usize) -> PathBuf {
        self.door(at).folder().join(PROC)
    }

    /// Its scripts see everything that runs behind these doors now, and nothing else of this computer.
    pub fn show_its_own(&self, at: usize) {
        let all: Vec<_> = self
            .commands()
            .into_iter()
            .map(|number| (number, PathBuf::from(format!("/proc/{number}"))))
            .collect();
        let all: Vec<_> = all.iter().map(|(at, path)| (*at, path.as_path())).collect();
        self.show(at, &all, None);
    }

    /// What runs behind these doors, by its number.
    pub fn commands(&self) -> Vec<u32> {
        let all = doors::commands(&self.folder.join("own-doors")).into_iter();
        all.filter_map(|one| u32::try_from(one).ok()).collect()
    }

    /// It is turned off and on again: whatever ran is gone.
    pub fn restart(&self, at: usize) {
        self.cut();
        doors::end_commands(&self.folder.join("own-doors"));
        self.set_up(
            at,
            &Setup {
                sees: true,
                ..Setup::default()
            },
        );
        self.show(at, &[], Some("00000000-0000-4000-8000-000000000000\n"));
    }

    /// It takes a connection and says nothing.
    pub fn silence(&self, at: usize) {
        self.write(at, SILENT, "");
    }

    /// Nothing answers for it any more, and what is open breaks.
    pub fn shut(&self, at: usize) {
        self.rename(at, CONFIG, PAUSED);
    }

    pub fn open_again(&self, at: usize) {
        self.rename(at, PAUSED, CONFIG);
    }

    /// An agent that holds the key of the person, and no other one.
    pub fn agent(&self) -> Agent {
        let socket = self.folder.join("agent");
        let mut command = Command::new("ssh-agent");
        command.arg("-D").arg("-a").arg(&socket);
        command.stdin(Stdio::null()).stdout(Stdio::null());
        let process = command.spawn().expect("ssh-agent starts");
        let agent = Agent { socket, process };
        let start = Instant::now();
        while UnixStream::connect(&agent.socket).is_err() {
            assert!(start.elapsed() < Duration::from_secs(20), "no agent");
            thread::sleep(Duration::from_millis(5));
        }
        let mut add = Command::new("ssh-add");
        add.arg("-q").arg(self.login());
        let added = add.env("SSH_AUTH_SOCK", &agent.socket).status();
        assert!(added.expect("ssh-add starts").success());
        agent
    }

    fn door(&self, at: usize) -> Door {
        self.doors.all().swap_remove(at)
    }

    fn write(&self, at: usize, name: &str, text: &str) {
        let file = self.door(at).folder().join(name);
        files::write_private(&file, text.as_bytes()).expect("written");
    }

    fn rename(&self, at: usize, from: &str, to: &str) {
        let door = self.door(at);
        fs::rename(door.folder().join(from), door.folder().join(to)).expect("renamed");
    }

    fn make_harmless(&self, at: usize) {
        let door = self.door(at);
        fs::create_dir_all(door.folder().join(HARMLESS)).expect("made");
        let text = format!("#!/bin/sh\necho \"${{0##*/}} $*\" >>'@SERVER@/{CALLED}'\nexit 1\n");
        let names = [
            "sudo",
            "poweroff",
            "shutdown",
            "reboot",
            "halt",
            "systemctl",
        ];
        door.inside()
            .programs(HARMLESS, &names.map(|name| (name, text.as_str())));
    }

    /// Gives the places where the programs of a Mac are found.
    fn make_a_mac(&self, at: usize) -> String {
        let folder = self.door(at).folder().to_owned();
        let _ = fs::remove_dir_all(folder.join(PROC));
        fs::create_dir_all(folder.join(PROC)).expect("made");
        let programs = folder.join(OF_A_MAC);
        if !programs.exists() {
            fs::create_dir_all(&programs).expect("made");
            // The `sh` of a Mac is an old bash, and that one has jobs without a terminal too.
            let bash = Path::new("/usr/bin/bash");
            symlink(bash, programs.join("sh")).expect("a link");
            for name in include_str!("system/of-a-mac").split_whitespace() {
                let real =
                    ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(|one| Path::new(one).join(name));
                if let Some(real) = real.into_iter().find(|path| path.exists()) {
                    symlink(real, programs.join(name)).expect("a link");
                }
            }
            self.door(at).inside().programs(
                HARMLESS,
                &[
                    ("uname", include_str!("system/uname")),
                    ("sysctl", include_str!("system/sysctl")),
                    ("sw_vers", "#!/bin/sh\necho 15.1\n"),
                    (
                        "caffeinate",
                        "#!/bin/sh\nwhile kill -0 \"$3\" 2>/dev/null; do sleep 0.1; done\n",
                    ),
                ],
            );
        }
        format!("{}:{}", folder.join(HARMLESS).display(), programs.display())
    }
}

impl Deref for OwnServers {
    type Target = Doors;

    fn deref(&self) -> &Doors {
        &self.doors
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn public(login: &Path) -> String {
    fs::read_to_string(login.with_extension("pub")).expect("read")
}

fn keygen(file: &Path, kind: &str) {
    let mut command = Command::new("ssh-keygen");
    command.args(["-q", "-t", kind, "-N", "", "-C", "", "-f"]);
    let made = command.arg(file).status();
    assert!(made.expect("ssh-keygen starts").success());
}
