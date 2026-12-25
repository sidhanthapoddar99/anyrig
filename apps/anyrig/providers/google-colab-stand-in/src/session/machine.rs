//! The machine of one session: a folder for `/content`, the programs that a session has, and everything that
//! runs in it.

use std::{
    fs,
    io::{self, Write},
    net::SocketAddr,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use rustix::process::{Pid, Signal, kill_process};
use serde_json::json;

use crate::wire::plain;

/// In the environment of everything that runs in one session, so that its end finds it all.
const SESSION: &str = "STAND_IN_SESSION";
/// The same for what one kernel started.
const KERNEL: &str = "STAND_IN_KERNEL";

/// What `nvidia-smi` shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gpu {
    pub name: String,
    pub mebibytes: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct Machine {
    /// Not the name of the session alone, because another stand-in may use the same name.
    mark: String,
    /// What `/content` is in this session.
    pub(crate) content: PathBuf,
    system: PathBuf,
    python: PathBuf,
    address: SocketAddr,
    /// The file of the clock that the whole test shares.
    clock: Option<PathBuf>,
}

/// What every session of a stand-in has in common.
pub(crate) struct Ground<'g> {
    pub(crate) python: &'g Path,
    pub(crate) address: SocketAddr,
    pub(crate) clock: Option<&'g Path>,
    pub(crate) has_unassign: bool,
}

impl Machine {
    /// `folder` is new and belongs to this session alone.
    pub(crate) fn new(folder: &Path, ground: &Ground<'_>, gpu: Option<&Gpu>) -> io::Result<Self> {
        let python = ground.python;
        fs::create_dir_all(folder)?;
        // The code inside asks for its folder and gets this name, without any link in it.
        let folder = fs::canonicalize(folder)?;
        let machine = Self {
            mark: folder.display().to_string(),
            content: folder.join("files"),
            system: folder.join("system"),
            python: python.to_owned(),
            address: ground.address,
            clock: ground.clock.map(Path::to_owned),
        };
        let package = machine.system.join("packages/google/colab");
        for folder in [&machine.content, &machine.system.join("bin"), &package] {
            fs::create_dir_all(folder)?;
        }
        // A session's own shell finds this Python by its name.
        symlink(python, machine.system.join("bin/python3"))?;
        fs::write(package.with_file_name("__init__.py"), "")?;
        fs::write(package.join("__init__.py"), "")?;
        let own = package.join("../../sitecustomize.py");
        fs::write(own, include_str!("sitecustomize.py"))?;
        if ground.has_unassign {
            fs::write(package.join("runtime.py"), include_str!("inside.py"))?;
        }
        if let Some(gpu) = gpu {
            machine.show_gpu(gpu, 0)?;
            let program = machine.system.join("bin/nvidia-smi");
            write_program(&program, python, include_str!("gpu.py"))?;
        }
        Ok(machine)
    }

    pub(crate) fn show_gpu(&self, gpu: &Gpu, used_percent: u32) -> io::Result<()> {
        let shown = json!({
            "name": gpu.name,
            "memory.total": gpu.mebibytes,
            "memory.used": 0,
            "utilization.gpu": used_percent,
        });
        fs::write(self.system.join("gpu"), shown.to_string())
    }

    /// A new interpreter for a kernel. Nothing of this computer's own settings goes in, and no login.
    pub(crate) fn interpreter(&self, kernel: &str) -> Command {
        let mut command = Command::new(&self.python);
        let path = format!("{}:/usr/bin:/bin", self.system.join("bin").display());
        command
            .args(["-u", "-c", include_str!("kernel.py")])
            .current_dir(&self.content)
            .env_clear()
            .env("PATH", path)
            .env("HOME", &self.system)
            .env("LANG", "C.UTF-8")
            .env("PYTHONPATH", self.system.join("packages"))
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("TBE_RUNTIME_ADDR", self.address.to_string())
            .env(SESSION, &self.mark)
            .env(KERNEL, format!("{}/{kernel}", self.mark))
            .envs(self.clock.iter().map(|file| ("STAND_IN_CLOCK", file)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        command
    }

    pub(crate) fn is_marked(&self, mark: &str) -> bool {
        self.mark == mark
    }

    /// The code with the folder of this session in place of `/content`.
    pub(crate) fn localized(&self, code: &str) -> String {
        code.replace("/content", &self.content.display().to_string())
    }

    /// The file behind a path of the files API: absolute, encoded and without its first slash. `None` for every
    /// place outside the session, and for each name that begins with a dot, because Jupyter's server denies that
    /// there is such a file unless somebody has set it otherwise.
    pub(crate) fn file(&self, path: &str) -> Option<PathBuf> {
        let path = plain(path);
        if path.split('/').any(|name| matches!(name, "" | "." | "..")) {
            return None;
        }
        if path == "content" {
            return Some(self.content.clone());
        }
        let whole = Path::new("/").join(&path);
        let rest = match path.strip_prefix("content/") {
            Some(rest) => Path::new(rest),
            None => whole.strip_prefix(&self.content).ok()?,
        };
        let is_hidden = |name: &std::ffi::OsStr| name.to_string_lossy().starts_with('.');
        let is_seen = !rest.iter().any(is_hidden);
        is_seen.then(|| self.content.join(rest))
    }

    /// Ends everything that this kernel started, also what runs on alone.
    pub(crate) fn end_programs_of(&self, kernel: &str) {
        end_marked(&format!("{KERNEL}={}/{kernel}", self.mark), &[]);
    }

    /// Ends the programs that run on alone, and leaves the interpreters.
    pub(crate) fn end_programs(&self, interpreters: &[u32]) {
        end_marked(&format!("{SESSION}={}", self.mark), interpreters);
    }

    /// The machine is gone, with everything on it.
    pub(crate) fn end(&self) {
        self.end_programs(&[]);
        if let Some(folder) = self.content.parent() {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

/// Ends every process with these words in its environment. Again and again, because one may start another in
/// between. Only Linux shows the environment, so elsewhere a program that runs on alone lives until it ends.
fn end_marked(words: &str, but: &[u32]) {
    for _ in 0..20 {
        let all = fs::read_dir("/proc").into_iter().flatten().flatten();
        let ids = all.filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok());
        let ours = |id: &u32| {
            let set = fs::read(format!("/proc/{id}/environ")).unwrap_or_default();
            set.split(|byte| *byte == 0)
                .any(|one| one == words.as_bytes())
        };
        let found: Vec<_> = ids.filter(|id| !but.contains(id) && ours(id)).collect();
        if found.is_empty() {
            return;
        }
        for id in found {
            signal(id, Signal::KILL);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub(crate) fn signal(id: u32, signal: Signal) {
    let id = i32::try_from(id).ok().and_then(Pid::from_raw);
    if let Some(id) = id {
        // It may have ended by itself.
        let _ = kill_process(id, signal);
    }
}

/// Another program writes it. A file that this one had open for writing cannot be started for a moment, because each
/// program that another thread starts just then holds it open too.
pub(crate) fn write_program(path: &Path, python: &Path, text: &str) -> io::Result<()> {
    let mut writing = Command::new("sh")
        .args(["-c", "cat >\"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    let mut to = writing.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
    to.write_all(format!("#!{} -I\n{text}", python.display()).as_bytes())?;
    drop(to);
    if writing.wait()?.success() {
        Ok(())
    } else {
        Err(io::Error::other("the program was not written"))
    }
}
