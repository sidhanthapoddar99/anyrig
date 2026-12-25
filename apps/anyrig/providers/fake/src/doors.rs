//! Where the fake's servers answer ssh. Behind each door stands the system's own `sshd`, as this same user,
//! with a config and keys of its own. Nothing of the computer's own sshd is used or changed.
//!
//! The test holds the ports and starts one `sshd` for each connection. So a connection is never too early,
//! each one goes by the keys that the server has at that moment, and nothing goes on once the test is over.

use std::{
    fs::{self, Permissions},
    net::{TcpListener, TcpStream},
    os::{
        fd::OwnedFd,
        unix::{fs::PermissionsExt, process::CommandExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
};

use anyrig_base::files;
use anyrig_provider_contract::Address;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    process::{Pid, Signal, kill_process, kill_process_group},
};
use serde::{Deserialize, Serialize};

use crate::{
    Trouble,
    inside::{Inside, NOW},
};

const SSHD: &str = "/usr/sbin/sshd";
pub(crate) const LOGINS: &str = "authorized-keys";
pub(crate) const CONFIG: &str = "sshd-config";
/// Its name while the server stands still.
pub(crate) const PAUSED: &str = "sshd-config-paused";
/// It is there for a server that takes a connection and says nothing.
pub(crate) const SILENT: &str = "silent";
/// The home that a login finds, so that no shell reads or writes the person's own files.
pub(crate) const HOME: &str = "home";
/// Begins everything in the home of the server's user, as a real login does. The `sshd` of this computer would
/// begin in the real home of whoever runs the tests, and what a command makes there would stay.
///
/// The variable goes first, because no real server has one with the whole command in it.
const IN_ITS_HOME: &str = "cd \"$HOME\" || exit 1; c=$SSH_ORIGINAL_COMMAND; unset SSH_ORIGINAL_COMMAND; \
                           [ -z \"$c\" ] && exec \"$SHELL\" -l; exec \"$SHELL\" -c \"$c\"";
/// The process ID of the test, beside its doors.
pub(crate) const OWNER: &str = "owner";
/// Programs that a test puts in the place of the system's own. It is empty until then.
pub(crate) const PROGRAMS: &str = "programs";
/// What `sshd` said about every connection so far.
pub(crate) const LOG: &str = "sshd.log";
/// Every command behind a door carries this with the folder of its doors, so that none of them outlives its
/// test. A port would not do, because the next test may get the same one.
const VARIABLE: &str = "ANYRIG_TEST_DOORS";
/// What a shell behind a door says when it listens.
pub const PROMPT: &str = "listens> ";
/// How often a door is looked at whose server may have ended.
const LOOK: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 10_000_000,
};

/// One port on this computer, and the folder with what the server behind it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Door {
    port: u16,
    user: String,
    folder: PathBuf,
}

/// Answers for as long as it lives.
pub struct Doors {
    folder: PathBuf,
    doors: Vec<Door>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    is_over: AtomicBool,
    taken: AtomicUsize,
    open: Mutex<Vec<Connection>>,
}

struct Connection {
    door: PathBuf,
    /// The key that opened the server it was made to. Another server may stand behind the door later.
    logins: Vec<u8>,
    /// Missing behind a silent door.
    sshd: Option<Child>,
    _stream: Option<TcpStream>,
}

impl Door {
    pub(crate) fn address(&self) -> Address {
        Address {
            host: "127.0.0.1".to_owned(),
            port: self.port,
            user: self.user.clone(),
        }
    }

    pub(crate) fn inside(&self) -> Inside<'_> {
        Inside(&self.folder)
    }

    /// Everything that the server behind it holds.
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// The server boots with what came with its start, and is there now. With `disk` it starts from a kept one.
    pub(crate) fn open(&self, boot: &str, trouble: Option<Trouble>, disk: Option<&Path>) {
        self.shut();
        files::private_folder(&self.folder).expect("a folder for the door");
        if let Some(disk) = disk {
            crate::disk::copy(disk, &self.folder);
        }
        let write = |name: &str, text: &str| {
            files::write_private(&self.folder.join(name), text.as_bytes()).expect("written");
        };
        let inside = self.inside();
        let login = if boot.starts_with("#cloud-config") {
            inside.boot(boot, trouble)
        } else {
            let refuses = trouble == Some(Trouble::NoTimer);
            // One that never opened ssh lets nobody in.
            inside.boot_container(boot, refuses).unwrap_or_default()
        };
        if disk.is_some_and(crate::disk::holds_a_timer) {
            // The timer that came along is past its time, and systemd makes up for a time that it missed.
            inside.turn_off();
        }
        write(LOGINS, &format!("{login}\n"));
        if trouble == Some(Trouble::AnotherHostKey) {
            let _ = fs::remove_file(inside.host_key());
            let mut keygen = Command::new("ssh-keygen");
            keygen.args(["-q", "-t", "ed25519", "-N", "", "-f"]);
            let made = keygen.arg(inside.host_key()).status();
            assert!(made.expect("ssh-keygen starts").success());
        }
        if trouble == Some(Trouble::Silent) {
            write(SILENT, "");
        }
        self.make_home();
        // Last, because the door is open once this is there.
        write(CONFIG, &self.config(&inside.host_key(), &inside.path(), ""));
    }

    pub(crate) fn make_home(&self) {
        for name in [HOME, PROGRAMS] {
            let folder = self.folder.join(name);
            // A command that is just ending on the server before may have made it again, and with other permissions.
            let _ = fs::set_permissions(&folder, Permissions::from_mode(0o700));
            files::private_folder(&folder).expect("a folder of the server");
        }
        // Without a file of its own, zsh asks a new person how it should be set up.
        for name in [".zshrc", ".profile"] {
            let (file, text) = (
                self.folder.join(HOME).join(name),
                format!("PS1='{PROMPT}'\n"),
            );
            files::write_private(&file, text.as_bytes()).expect("written");
        }
    }

    /// What its `sshd` goes by. `more` is what else every command finds in its environment.
    pub(crate) fn config(&self, host_key: &Path, path: &str, more: &str) -> String {
        let folder = self.folder.display();
        let all = self.folder.parent().expect("the folder of all doors");
        format!(
            "HostKey \"{}\"
AuthorizedKeysFile \"{folder}/{LOGINS}\"
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
PidFile none
StrictModes no
PermitUserRC no
PermitUserEnvironment no
PrintMotd no
PrintLastLog no
SetEnv \"{VARIABLE}={}\" \"HOME={folder}/{HOME}\" \"PATH={folder}/{PROGRAMS}:{path}\" \"DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent\"{more}
ForceCommand {IN_ITS_HOME}
",
            host_key.display(),
            all.display()
        )
    }

    /// The server stands still, and nothing answers for it.
    pub(crate) fn pause(&self) {
        let _ = fs::rename(self.folder.join(CONFIG), self.folder.join(PAUSED));
        self.inside().stop_container();
    }

    /// The server runs again after that.
    pub(crate) fn go_on(&self) {
        self.inside().start_container();
        let _ = fs::rename(self.folder.join(PAUSED), self.folder.join(CONFIG));
    }

    pub(crate) fn shut(&self) {
        let _ = fs::remove_file(self.folder.join(CONFIG));
        self.inside().stop_container();
        let home = self.folder.join(HOME);
        if home.join(".anyrig/jobs").exists() {
            // A job goes on without a connection, and ends with its server.
            end_all(carrying(&format!("HOME={}", home.display())));
        }
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Doors {
    pub(crate) fn open(folder: &Path, most: usize) -> Self {
        assert!(
            Path::new(SSHD).exists(),
            "These tests need the system's sshd at {SSHD}, such as from the package openssh-server"
        );
        files::private_folder(folder).expect("a folder for the doors");
        let owner = std::process::id().to_string();
        files::write_private(&folder.join(OWNER), owner.as_bytes()).expect("written");
        let user = Command::new("id").arg("-un").output().expect("id starts");
        let user = String::from_utf8(user.stdout).expect("a name");
        let listeners: Vec<_> = (0..most)
            .map(|_| TcpListener::bind(("127.0.0.1", 0)).expect("a free port"))
            .collect();
        let port = |one: &TcpListener| one.local_addr().expect("a port").port();
        let doors: Vec<_> = listeners
            .iter()
            .map(|one| Door {
                port: port(one),
                user: user.trim().to_owned(),
                folder: folder.join(port(one).to_string()),
            })
            .collect();
        let shared = Arc::new(Shared::default());
        let (its, folders) = (
            shared.clone(),
            doors.iter().map(|door| door.folder.clone()).collect(),
        );
        Self {
            folder: folder.to_owned(),
            doors,
            shared,
            thread: Some(thread::spawn(move || answer(&listeners, folders, &its))),
        }
    }

    /// The time in the cloud, for the clocks of the servers.
    pub(crate) fn tell_time(folder: &Path, second: i64) {
        if folder.is_dir() {
            files::write_private(&folder.join(NOW), second.to_string().as_bytes())
                .expect("written");
        }
    }

    pub(crate) fn all(&self) -> Vec<Door> {
        self.doors.clone()
    }

    /// The home of the user behind the first door.
    pub fn home(&self) -> PathBuf {
        self.doors[0].folder.join(HOME)
    }

    /// A program in here is found behind the first door before the system's own.
    pub fn programs(&self) -> PathBuf {
        self.doors[0].folder.join(PROGRAMS)
    }

    /// The files of the server behind the first door, as root there sees them.
    pub fn root(&self) -> PathBuf {
        self.doors[0].folder.join("root")
    }

    /// How many connections were made so far.
    pub fn taken(&self) -> usize {
        self.shared.taken.load(Ordering::SeqCst)
    }

    /// Every connection breaks now, as when a cable is pulled and the computer notices.
    pub fn cut(&self) {
        for connection in self.shared.open().iter_mut() {
            connection.end();
        }
    }

    /// The connections that are open now go silent and stay open. New ones are answered.
    pub fn freeze(&self) {
        for connection in self.shared.open().iter() {
            connection.tell(Signal::STOP);
        }
    }
}

impl Drop for Doors {
    fn drop(&mut self) {
        self.shared.is_over.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.cut();
        for door in &self.doors {
            door.shut();
        }
        end_commands(&self.folder);
    }
}

impl Shared {
    fn open(&self) -> MutexGuard<'_, Vec<Connection>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Connection {
    fn tell(&self, signal: Signal) {
        if let Some(sshd) = &self.sshd {
            // Its group has the parts that sshd starts, and not the commands, which get one of their own.
            let _ = kill_process_group(Pid::from_child(sshd), signal);
        }
    }

    fn end(&mut self) {
        self.tell(Signal::KILL);
        if let Some(mut sshd) = self.sshd.take() {
            let _ = sshd.wait();
        }
        self._stream = None;
    }

    /// Whether its server still stands behind the door.
    fn is_there(&self) -> bool {
        self.door.join(CONFIG).exists()
            && fs::read(self.door.join(LOGINS)).is_ok_and(|logins| logins == self.logins)
    }

    fn is_over(&mut self) -> bool {
        let sshd = self.sshd.as_mut();
        sshd.is_some_and(|sshd| sshd.try_wait().is_ok_and(|status| status.is_some()))
    }
}

fn answer(listeners: &[TcpListener], folders: Vec<PathBuf>, shared: &Shared) {
    while !shared.is_over.load(Ordering::SeqCst) {
        let mut waits: Vec<_> = listeners
            .iter()
            .map(|one| PollFd::new(one, PollFlags::IN))
            .collect();
        let _ = poll(&mut waits, Some(&LOOK));
        let ready: Vec<_> = waits
            .iter()
            .map(|one| one.revents().contains(PollFlags::IN))
            .collect();
        for (at, _) in ready.into_iter().enumerate().filter(|(_, ready)| *ready) {
            let Ok((stream, _)) = listeners[at].accept() else {
                continue;
            };
            if let Some(connection) = connect(stream, &folders[at]) {
                shared.taken.fetch_add(1, Ordering::SeqCst);
                shared.open().push(connection);
            }
        }
        shared.open().retain_mut(|one| {
            if !one.is_there() {
                one.end();
            }
            !one.is_over() && (one.sshd.is_some() || one._stream.is_some())
        });
    }
}

/// Nothing when no server is behind this door. The connection is then closed at once.
fn connect(stream: TcpStream, door: &Path) -> Option<Connection> {
    let config = door.join(CONFIG);
    if !config.exists() {
        return None;
    }
    let door = door.to_owned();
    let logins = fs::read(door.join(LOGINS)).unwrap_or_default();
    if door.join(SILENT).exists() {
        return Some(Connection {
            door,
            logins,
            sshd: None,
            _stream: Some(stream),
        });
    }
    let other = stream.try_clone().expect("another handle");
    let log = fs::File::options()
        .append(true)
        .create(true)
        .open(door.join(LOG))
        .map_or_else(|_| Stdio::null(), Stdio::from);
    let sshd = Command::new(SSHD)
        .args(["-i", "-e", "-f"])
        .arg(&config)
        .process_group(0)
        .stdin(OwnedFd::from(stream))
        .stdout(OwnedFd::from(other))
        .stderr(log)
        .spawn();
    Some(Connection {
        door,
        logins,
        sshd: Some(sshd.expect("sshd starts")),
        _stream: None,
    })
}

/// Ends what a test has left behind these doors.
pub(crate) fn end_commands(folder: &Path) {
    end_all(commands(folder));
}

fn end_all(processes: Vec<i32>) {
    for process in processes {
        if let Some(process) = Pid::from_raw(process) {
            let _ = kill_process(process, Signal::KILL);
        }
    }
}

/// What runs behind these doors now, by its process ID. Only Linux says what a program carries. Elsewhere such a
/// command has to end by itself.
pub(crate) fn commands(folder: &Path) -> Vec<i32> {
    carrying(&format!("{VARIABLE}={}", folder.display()))
}

fn carrying(mark: &str) -> Vec<i32> {
    let all = fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|one| {
        let process = one.file_name().to_str()?.parse().ok()?;
        let its = fs::read(one.path().join("environ")).ok()?;
        let mut words = its.split(|byte| *byte == 0);
        words.any(|word| word == mark.as_bytes()).then_some(process)
    })
    .collect()
}
