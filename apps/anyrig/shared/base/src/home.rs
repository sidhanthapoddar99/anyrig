//! The one folder where anyrig keeps everything for a person: `~/.anyrig`, or the folder that
//! `ANYRIG_HOME` names.

use std::{
    env, fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

use crate::{files, lock::Lock};

/// The variable that moves the home, so that a test or a second copy never shares the real one.
pub const VARIABLE: &str = "ANYRIG_HOME";
/// What the name of a server's proof ends with. The server's record ID stands before it.
const PROOF: &str = ".json";
/// What the name of such a file begins with. The process ID follows.
const WEB_SIGN_IN: &str = "web-sign-in-";
/// The same for the page that hands a browser the key.
const WAY_IN: &str = "open-";

#[derive(Clone, Debug)]
pub struct Home {
    root: PathBuf,
}

/// How the files of a home stand. See [`Home::mark`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark([Option<(u64, u64, i64, i64)>; 7]);

impl Home {
    /// The home of this user, made when it is missing.
    pub fn open() -> Result<Self, Refusal> {
        Self::at(&Self::place()?)
    }

    /// Where the home of this user is, or would be.
    pub fn place() -> Result<PathBuf, Refusal> {
        match env::var_os(VARIABLE) {
            Some(path) if path.is_empty() => Err(Refusal::new(
                Cause::Home,
                format!("{VARIABLE} is set and empty"),
                format!("Give it a folder, or unset it: unset {VARIABLE}"),
            )),
            Some(path) => Ok(PathBuf::from(path)),
            None => env::home_dir()
                .filter(|path| path.is_absolute())
                .map(|path| path.join(".anyrig"))
                .ok_or_else(|| {
                    Refusal::new(
                        Cause::Home,
                        "This user has no home folder",
                        format!("Set {VARIABLE} to a folder of your own"),
                    )
                }),
        }
    }

    /// The home at `root`, made when it is missing. Its parent must exist, because a misspelled path
    /// should not make a second, empty home.
    pub fn at(root: &Path) -> Result<Self, Refusal> {
        let root = std::path::absolute(root).map_err(|e| files::refusal(root, "resolved", &e))?;
        files::private_folder(&root)?;
        local_disk(&root)?;
        let home = Self { root };
        for folder in home.folders() {
            files::private_folder(&folder)?;
        }
        Ok(home)
    }

    /// Every folder that is always there.
    fn folders(&self) -> [PathBuf; 9] {
        [
            self.node(),
            self.locks(),
            self.backups(),
            self.servers(),
            self.all_kept(),
            self.all_keys(),
            self.runs(),
            self.service(),
            self.answers(),
        ]
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The file the person edits.
    pub fn config(&self) -> PathBuf {
        self.root.join("config.toml")
    }

    pub fn database(&self) -> PathBuf {
        self.root.join("anyrig.db")
    }

    /// This computer's key pair.
    pub fn node(&self) -> PathBuf {
        self.root.join("node")
    }

    /// Copies of the database from before a change of its shape.
    pub fn backups(&self) -> PathBuf {
        self.root.join("backups")
    }

    /// What belongs to one server each and must outlive the database.
    fn servers(&self) -> PathBuf {
        self.root.join("servers")
    }

    /// The proof that this computer started a server. It is there from before the provider is asked until
    /// the provider has said that the server is gone.
    pub fn proof(&self, server: &RecordId) -> PathBuf {
        self.servers().join(format!("{server}{PROOF}"))
    }

    /// The servers that have such a proof, oldest first.
    pub fn proofs(&self) -> Result<Vec<RecordId>, Refusal> {
        proofs_in(&self.servers())
    }

    /// What belongs to one bucket, snapshot or image each. It is a folder of its own, because everything in the
    /// one for servers is taken for a server.
    fn all_kept(&self) -> PathBuf {
        self.root.join("kept")
    }

    /// The proof that this computer made a bucket, a snapshot or an image. It lives as long as that of a server.
    pub fn kept_proof(&self, kept: &RecordId) -> PathBuf {
        self.all_kept().join(format!("{kept}{PROOF}"))
    }

    /// The kept things that have such a proof, oldest first.
    pub fn kept_proofs(&self) -> Result<Vec<RecordId>, Refusal> {
        proofs_in(&self.all_kept())
    }

    fn all_keys(&self) -> PathBuf {
        self.root.join("keys")
    }

    /// The folder with everything that ssh needs for one server. It is there for as long as the proof is.
    pub fn keys(&self, server: &RecordId) -> PathBuf {
        self.all_keys().join(server.as_str())
    }

    fn runs(&self) -> PathBuf {
        self.root.join("runs")
    }

    /// The folder with what one command printed on its server.
    pub fn run(&self, run: &RecordId) -> PathBuf {
        self.runs().join(run.as_str())
    }

    pub fn stdout(&self, run: &RecordId) -> PathBuf {
        self.run(run).join("stdout")
    }

    pub fn stderr(&self, run: &RecordId) -> PathBuf {
        self.run(run).join("stderr")
    }

    /// How many calls every program of the home `root` made at each provider. The folder is there from the first
    /// call on.
    pub fn calls_in(root: &Path) -> PathBuf {
        root.join("calls")
    }

    /// The sign-in that a running service leaves for the program that takes its place in the same process.
    /// It is there only for that moment.
    pub fn web_sign_in(&self, process: u32) -> PathBuf {
        self.root.join(format!("{WEB_SIGN_IN}{process}"))
    }

    /// What the background service keeps.
    fn service(&self) -> PathBuf {
        self.root.join("service")
    }

    /// The lock that the one background service of this home holds for as long as it lives.
    pub fn service_lock(&self) -> PathBuf {
        self.lock("service")
    }

    /// Whether the background service of this home runs. The system frees its lock when it dies, so this is never
    /// true for one that was killed.
    pub fn service_runs(&self) -> bool {
        matches!(Lock::is_held(&self.service_lock()), Ok(true))
    }

    /// Where the background service listens for the other programs of this home.
    pub fn service_socket(&self) -> PathBuf {
        self.service().join("socket")
    }

    /// What the background service said last about itself.
    pub fn service_state(&self) -> PathBuf {
        self.service().join("state.json")
    }

    /// What the background service did. The one before it ends with `.old`.
    pub fn service_log(&self) -> PathBuf {
        self.service().join("log")
    }

    /// The page that sends a browser to the web page with a key. `word` tells it from every other one.
    pub fn way_in(&self, word: &str) -> PathBuf {
        self.service().join(format!("{WAY_IN}{word}.html"))
    }

    /// Those pages that are there.
    pub fn ways_in(&self) -> Result<Vec<PathBuf>, Refusal> {
        let mut files = inside(&self.service())?;
        files.retain(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with(WAY_IN) && name.ends_with(".html")
        });
        Ok(files)
    }

    /// Price lists that a provider's adapter keeps, when it keeps any.
    pub fn prices(&self) -> PathBuf {
        self.root.join("prices")
    }

    fn answers(&self) -> PathBuf {
        self.root.join("answers")
    }

    /// What a provider answered to one question, for the next program that asks the same.
    pub fn answer(&self, question: &str) -> PathBuf {
        self.answers().join(format!("{question}.json"))
    }

    /// What anyrig remembers about its own updates.
    pub fn update_state(&self) -> PathBuf {
        self.root.join("update.json")
    }

    /// A mark that is another one once any anyrig has changed what this home holds: a record, a proof, the
    /// config, what is known of updates or what the background service says of itself. It opens no file, so a screen can ask for it many times a second.
    pub fn mark(&self) -> Mark {
        let database = self.database();
        let mut log = database.clone().into_os_string();
        log.push("-wal");
        let files = [
            database,
            log.into(),
            self.config(),
            self.servers(),
            self.all_kept(),
            self.update_state(),
            self.service_state(),
        ];
        Mark(files.map(|path| {
            let of = fs::metadata(path).ok()?;
            // Whoever only reads the database makes an empty log and deletes it again.
            (of.len() > 0).then(|| (of.ino(), of.len(), of.mtime(), of.mtime_nsec()))
        }))
    }

    /// Deletes everything anyrig keeps here, and gives back what it left. It deletes only files it knows by
    /// name and folders that are then empty, because `ANYRIG_HOME` may name a folder that holds more.
    pub fn purge(self) -> Result<Vec<PathBuf>, Refusal> {
        for name in [
            "config.toml",
            "anyrig.db",
            "anyrig.db-wal",
            "anyrig.db-shm",
            "update.json",
        ] {
            gone(&self.root.join(name), fs::remove_file)?;
        }
        for name in ["key", "computer"] {
            gone(&self.node().join(name), fs::remove_file)?;
        }
        for name in ["socket", "state.json", "log", "log.old"] {
            gone(&self.service().join(name), fs::remove_file)?;
        }
        for (folder, start, end) in [
            (self.locks(), "", ".lock"),
            (self.backups(), "anyrig-version-", ".db"),
            (self.servers(), "rec_", PROOF),
            (self.all_kept(), "rec_", PROOF),
            (self.root.clone(), WEB_SIGN_IN, ""),
            (self.answers(), "", ".json"),
            (self.service(), WAY_IN, ".html"),
            (self.prices(), "", ".json"),
            (Self::calls_in(&self.root), "", ".json"),
            (Self::calls_in(&self.root), "", ".lock"),
        ] {
            for path in inside(&folder)? {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if name.starts_with(start) && name.ends_with(end) {
                    gone(&path, fs::remove_file)?;
                }
            }
        }
        for folder in [self.all_keys(), self.runs()] {
            for path in inside(&folder)? {
                let name = path.file_name().and_then(|name| name.to_str());
                if name.is_some_and(|name| name.parse::<RecordId>().is_ok()) {
                    gone(&path, fs::remove_dir_all)?;
                }
            }
        }
        let last = [self.prices(), Self::calls_in(&self.root), self.root.clone()];
        for folder in self.folders().into_iter().chain(last) {
            if inside(&folder)?.is_empty() {
                gone(&folder, fs::remove_dir)?;
            }
        }
        inside(&self.root)
    }

    fn locks(&self) -> PathBuf {
        self.root.join("locks")
    }

    /// The lock file for one piece of work, such as a server's record ID.
    pub fn lock(&self, name: &str) -> PathBuf {
        self.locks().join(format!("{name}.lock"))
    }

    /// Held while the home itself is made or changed: its key, or its database's shape.
    pub fn setup_lock(&self) -> Result<Lock, Refusal> {
        Lock::wait(&self.lock("setup"))
    }
}

/// The records whose proofs lie in this folder, oldest first.
fn proofs_in(folder: &Path) -> Result<Vec<RecordId>, Refusal> {
    let id = |path: PathBuf| {
        path.file_name()?
            .to_str()?
            .strip_suffix(PROOF)?
            .parse()
            .ok()
    };
    Ok(inside(folder)?.into_iter().filter_map(id).collect())
}

/// Removes one path. One that is gone already is fine.
fn gone(path: &Path, remove: fn(PathBuf) -> io::Result<()>) -> Result<(), Refusal> {
    match remove(path.to_owned()) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(files::refusal(path, "deleted", &e)),
        _ => Ok(()),
    }
}

/// What a folder holds, sorted. A missing folder holds nothing.
fn inside(folder: &Path) -> Result<Vec<PathBuf>, Refusal> {
    let read = || -> io::Result<Vec<PathBuf>> {
        fs::read_dir(folder)?
            .map(|entry| Ok(entry?.path()))
            .collect()
    };
    match read() {
        Ok(mut paths) => {
            paths.sort();
            Ok(paths)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(files::refusal(folder, "read", &e)),
    }
}

/// Refuses a network drive, because SQLite's shared mode loses data there.
fn local_disk(root: &Path) -> Result<(), Refusal> {
    let disk = rustix::fs::statfs(root).map_err(|e| files::refusal(root, "checked", &e.into()))?;
    if is_network(&disk) {
        return Err(Refusal::new(
            Cause::Home,
            format!(
                "{} is on a network drive, where the database can lose records",
                root.display()
            ),
            format!("Set {VARIABLE} to a folder on a disk of this computer"),
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn is_network(disk: &rustix::fs::StatFs) -> bool {
    /// `MNT_LOCAL` in the system's `sys/mount.h`.
    const LOCAL: u32 = 0x1000;
    disk.f_flags & LOCAL == 0
}

#[cfg(not(target_os = "macos"))]
fn is_network(disk: &rustix::fs::StatFs) -> bool {
    // The numbers from the kernel's `linux/magic.h` and from each file system's own source, in order: NFS,
    // SMB, CIFS, SMB2, 9P (a Windows drive under WSL), Ceph, AFS, Coda.
    const NETWORK: [u32; 8] = [
        0x6969,
        0x517b,
        0xff53_4d42,
        0xfe53_4d42,
        0x0102_1997,
        0x00c3_6400,
        0x5346_414f,
        0x7375_7245,
    ];
    // The field's type differs between processors, and each number fits in its low 32 bits.
    let kind = (i128::from(disk.f_type) & 0xffff_ffff) as u32;
    NETWORK.contains(&kind)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).expect("it exists").permissions().mode() & 0o777
    }

    #[test]
    fn makes_a_home_only_its_owner_can_open() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        for folder in home.folders().into_iter().chain([home.root().to_owned()]) {
            assert_eq!(mode(&folder), 0o700, "{}", folder.display());
        }
        Home::at(home.root()).expect("the same home opens again");
    }

    #[test]
    fn refuses_a_home_others_can_open_and_says_the_fix() {
        let dir = tempfile::tempdir().expect("a folder");
        let root = dir.path().join("home");
        Home::at(&root).expect("a home");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o770)).expect("chmod");
        let refusal = Home::at(&root).expect_err("others can write to it");
        assert_eq!(refusal.cause, Cause::Home);
        assert_eq!(refusal.fix, format!("chmod 700 {}", root.display()));
    }

    #[test]
    fn a_purge_deletes_only_what_anyrig_made() {
        let dir = tempfile::tempdir().expect("a folder");
        let root = dir.path().join("home");
        let home = Home::at(&root).expect("a home");
        let id = RecordId::from_parts(1, [1; 10]);
        for folder in [home.keys(&id), home.run(&id)] {
            fs::create_dir(&folder).expect("made");
            fs::write(folder.join("key"), "").expect("written");
        }
        fs::create_dir(home.prices()).expect("made");
        for path in [
            home.config(),
            home.database(),
            home.lock("setup"),
            home.web_sign_in(4711),
            home.proof(&id),
            home.backups().join("anyrig-version-1.db"),
            home.answer("offers-fake"),
            home.prices().join("aws-us-east-1.json"),
            home.way_in("1"),
            home.service_socket(),
            home.service_state(),
            home.service_log(),
            home.service_log().with_extension("old"),
        ] {
            fs::write(path, "").expect("written");
        }
        assert_eq!(home.purge().expect("purged"), Vec::<PathBuf>::new());
        assert!(!root.exists());

        let home = Home::at(&root).expect("a home");
        let (photo, copy) = (root.join("photo.jpg"), home.backups().join("work.tar"));
        let other = home.all_keys().join("of-my-own");
        for path in [&photo, &copy, &other] {
            fs::write(path, "").expect("written");
        }
        assert_eq!(
            home.purge().expect("purged"),
            [root.join("backups"), root.join("keys"), photo.clone()]
        );
        assert!(photo.exists() && copy.exists() && other.exists());
    }

    #[test]
    fn lists_the_servers_that_have_a_proof_and_nothing_else() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let ids = [1, 2].map(|at| RecordId::from_parts(at, [7; 10]));
        for id in &ids {
            files::write_private(&home.proof(id), b"{}").expect("written");
        }
        for other in ["notes.json", "rec_1.json", ".json"] {
            fs::write(home.servers().join(other), "").expect("written");
        }
        // Half a file that a killed program left.
        fs::write(home.proof(&ids[0]).with_extension("json.7.new"), "").expect("written");
        assert_eq!(home.proofs().expect("read"), ids);
    }

    #[test]
    fn refuses_a_link_in_place_of_a_folder() {
        let dir = tempfile::tempdir().expect("a folder");
        let root = dir.path().join("home");
        let home = Home::at(&root).expect("a home");
        fs::remove_dir(home.node()).expect("an empty folder");
        std::os::unix::fs::symlink(dir.path(), home.node()).expect("a link");
        assert_eq!(Home::at(&root).expect_err("a link").cause, Cause::Home);
        assert!(Home::at(&dir.path().join("missing").join("home")).is_err());
    }
}
