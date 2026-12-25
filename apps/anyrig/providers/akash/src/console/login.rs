//! The key of the Console. It stays where Akash's own command `akt` keeps it: it is read from there with each
//! run, and it is never copied, never shown and never written.

use std::{
    env, fmt, io,
    path::{Path, PathBuf},
};

use anyrig_base::files;
use anyrig_provider_contract::{Failure, FailureKind};
use tokio::sync::OnceCell;

const FILE: &str = "console-api-key";
/// The one profile that takes the key from a variable. A variable that silently won over a named login would
/// open another account.
const FROM_ENV: &str = "env";
const VARIABLE: &str = "AKT_CONSOLE_API_KEY";
const HOME: &str = "AKT_HOME";

/// It has no `Display`, and its `Debug` does not show it, because both end in logs and in messages.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Key(String);

impl Key {
    /// `None` for a text that no header can carry.
    fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let is_plain = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_graphic());
        is_plain.then(|| Self(text.to_owned()))
    }

    /// For the header of a request, and for nothing else.
    pub(crate) fn for_header(&self) -> String {
        self.0.clone()
    }

    /// The text without the key in it, should an answer ever repeat it.
    pub(crate) fn hide_in(&self, text: &str) -> String {
        text.replace(&self.0, "…")
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(..)")
    }
}

/// One profile's login.
pub(crate) struct Login {
    pub(crate) profile: String,
    /// The folder of `akt`. That of the person who runs this, when none is named.
    folder: Option<PathBuf>,
    /// Read once, so that one program never changes from one account to another halfway.
    key: OnceCell<Key>,
}

impl Login {
    pub(crate) fn new(profile: String, folder: Option<PathBuf>) -> Self {
        Self {
            profile,
            folder,
            key: OnceCell::new(),
        }
    }

    pub(crate) async fn key(&self) -> Result<&Key, Failure> {
        self.key.get_or_try_init(async || self.find()).await
    }

    /// The key, once a request has needed it.
    pub(crate) fn known(&self) -> Option<&Key> {
        self.key.get()
    }

    fn find(&self) -> Result<Key, Failure> {
        let profile = self.profile.as_str();
        // It becomes a part of a path.
        let is_name = !profile.is_empty()
            && !profile.starts_with('.')
            && profile
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
        if !is_name {
            return Err(no_login(
                format!("{profile:?} is no name of a login for Akash"),
                "Give the account in anyrig's config the name of a context of akt as its profile",
            ));
        }
        if profile == FROM_ENV && self.folder.is_none() {
            return from_variable();
        }
        let folder = match &self.folder {
            Some(folder) => folder.clone(),
            None => folder_of_this_user()?,
        };
        self.from_file(&folder.join("contexts").join(profile).join(FILE))
    }

    fn from_file(&self, file: &Path) -> Result<Key, Failure> {
        let found = files::read_private(file).map_err(|why| no_login(why.message, why.fix))?;
        let shown = file.display();
        let Some(found) = found else {
            return Err(self.make_one(format!("There is no key for Akash at {shown}")));
        };
        std::str::from_utf8(&found)
            .ok()
            .and_then(Key::read)
            .ok_or_else(|| self.make_one(format!("{shown} holds no key")))
    }

    fn make_one(&self, why: String) -> Failure {
        let profile = &self.profile;
        no_login(
            why,
            format!(
                "Make a key at console.akash.network under Settings, API Keys, then run: \
                 akt context create {profile} --network mainnet --auth-method console-api && \
                 akt console login --context {profile}"
            ),
        )
    }
}

fn from_variable() -> Result<Key, Failure> {
    let found = env::var(VARIABLE).ok();
    found.as_deref().and_then(Key::read).ok_or_else(|| {
        no_login(
            format!("The profile is {FROM_ENV:?}, and {VARIABLE} holds no key"),
            format!("Set {VARIABLE}, or name a context of akt as the profile"),
        )
    })
}

/// Where `akt` keeps its contexts. A build for tests reads only a folder that somebody named, and never the
/// person's own.
fn folder_of_this_user() -> Result<PathBuf, Failure> {
    let named = env::var_os(HOME).filter(|path| !path.is_empty());
    if let Some(named) = named {
        return Ok(PathBuf::from(named));
    }
    if cfg!(any(test, feature = "only-here")) {
        let why = "This build is for tests, and no test named a login for it";
        return Err(no_login(why, format!("Set {HOME}")));
    }
    let home = env::home_dir().filter(|path| path.is_absolute());
    let home = home.ok_or_else(|| {
        let why = io::Error::from(io::ErrorKind::NotFound);
        no_login(
            format!("This user has no home folder: {why}"),
            format!("Set {HOME}"),
        )
    })?;
    Ok(home.join(".config").join("akt"))
}

fn no_login(why: impl Into<String>, fix: impl Into<String>) -> Failure {
    Failure::new(FailureKind::NoLogin, why).with_fix(fix)
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt};

    use super::*;

    fn write(folder: &Path, profile: &str, text: &str, mode: u32) {
        let place = folder.join("contexts").join(profile);
        fs::create_dir_all(&place).expect("a folder");
        let file = place.join(FILE);
        fs::write(&file, text).expect("a file");
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).expect("its rights");
    }

    #[tokio::test]
    async fn a_key_is_read_and_never_shown() {
        let folder = tempfile::tempdir().expect("a folder");
        write(folder.path(), "work", "ac.sk.very-secret\n", 0o600);
        let login = Login::new("work".to_owned(), Some(folder.path().to_owned()));
        let key = login.key().await.expect("a key");
        assert_eq!(key.for_header(), "ac.sk.very-secret");
        assert_eq!(format!("{key:?}"), "Key(..)");
        assert_eq!(key.hide_in("no ac.sk.very-secret here"), "no … here");
    }

    #[tokio::test]
    async fn a_wrong_login_is_refused_without_its_text() {
        let folder = tempfile::tempdir().expect("a folder");
        write(folder.path(), "open", "very-secret", 0o644);
        write(folder.path(), "empty", " \n", 0o600);
        write(folder.path(), "lines", "very-secret\nsecond", 0o600);
        for profile in [
            "open", "empty", "lines", "missing", "", "../work", "a/b", ".",
        ] {
            let login = Login::new(profile.to_owned(), Some(folder.path().to_owned()));
            let why = login.key().await.expect_err(profile);
            assert_eq!(why.kind, FailureKind::NoLogin, "{profile}");
            assert!(why.fix.is_some(), "{profile}");
            assert!(!format!("{why:?}").contains("very-secret"), "{profile}");
        }
    }
}
