//! The key of an account, as Vast.ai's own command keeps it: one line in one file.
//!
//! anyrig only reads that file. The variable `VAST_API_KEY` is left alone, although that command prefers it,
//! because it may belong to another account than the one that a record names.

use std::{
    env, fmt,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use anyrig_base::files;
use anyrig_provider_contract::{Failure, FailureKind};

/// More than any key.
const MOST: u64 = 4 << 10;
/// A build for tests reads no login that a test did not name.
const ONLY_HERE: bool = cfg!(any(test, feature = "only-here"));

/// It goes into one header and nowhere else.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Key(String);

impl Key {
    pub(crate) fn header(&self) -> String {
        format!("Bearer {}", self.0)
    }

    /// The text without this key, should Vast.ai ever repeat it in an answer.
    pub(crate) fn hidden_in(&self, text: &str) -> String {
        text.replace(&self.0, "(hidden)")
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(hidden)")
    }
}

#[derive(Debug)]
pub(crate) struct Login {
    pub(crate) profile: String,
    /// The file that a test names, in place of the person's own.
    file: Option<PathBuf>,
    /// Kept from the first request on, until Vast.ai refuses it.
    key: Mutex<Option<Key>>,
}

impl Login {
    pub(crate) fn new(profile: String, file: Option<PathBuf>) -> Self {
        Self {
            profile,
            file,
            key: Mutex::new(None),
        }
    }

    pub(crate) fn key(&self) -> Result<Key, Failure> {
        let mut kept = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(key) = &*kept {
            return Ok(key.clone());
        }
        let key = self.read()?;
        *kept = Some(key.clone());
        Ok(key)
    }

    /// The next request reads the file again, because the person may have put a new key there.
    pub(crate) fn forget(&self) {
        *self.key.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// The exact way to a login for this profile.
    pub(crate) fn how_to_log_in(&self) -> String {
        let make = "Make a key at https://cloud.vast.ai/manage-keys/, then";
        if self.profile == "default" {
            return format!("{make}: vastai set api-key <key>");
        }
        format!(
            "{make}: XDG_CONFIG_HOME=~/.config/vastai-accounts/{} vastai set api-key <key>",
            self.profile
        )
    }

    fn read(&self) -> Result<Key, Failure> {
        if !is_plain(&self.profile) {
            return Err(Failure::new(
                FailureKind::NoLogin,
                format!("{:?} is no name of a login at Vast.ai", self.profile),
            )
            .with_fix("Use a name with small letters, digits, - and _ in anyrig's config"));
        }
        for file in self.files()? {
            let text = files::read_unknown(&file, MOST)
                .map_err(|why| self.none(format!("{} is no login: {why}", file.display())))?;
            if let Some(text) = text {
                return self.checked(&file, &text);
            }
        }
        Err(self.none(format!(
            "There is no key of Vast.ai for the login {:?}",
            self.profile
        )))
    }

    /// Where the key can lie, in the order in which Vast.ai's own command looks.
    fn files(&self) -> Result<Vec<PathBuf>, Failure> {
        if let Some(file) = &self.file {
            return Ok(vec![file.clone()]);
        }
        if ONLY_HERE {
            return Err(self.none("This build is for tests and reads no login of this computer"));
        }
        let folder = |name: &str| env::var_os(name).filter(|value| !value.is_empty());
        let home = folder("HOME").map(PathBuf::from);
        let home = home.ok_or_else(|| self.none("HOME is not set, so no login can be found"))?;
        let config = home.join(".config");
        let inside = |config: &Path| config.join("vastai").join("vast_api_key");
        if self.profile != "default" {
            let own = config.join("vastai-accounts").join(&self.profile);
            return Ok(vec![inside(&own)]);
        }
        let config = folder("XDG_CONFIG_HOME").map_or(config, PathBuf::from);
        Ok(vec![inside(&config), home.join(".vast_api_key")])
    }

    fn checked(&self, file: &Path, text: &[u8]) -> Result<Key, Failure> {
        let key = std::str::from_utf8(text).unwrap_or_default().trim();
        // It becomes a line of the request, so nothing in it may end that line.
        if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(self.none(format!("{} holds no key", file.display())));
        }
        Ok(Key(key.to_owned()))
    }

    fn none(&self, why: impl Into<String>) -> Failure {
        Failure::new(FailureKind::NoLogin, why).with_fix(self.how_to_log_in())
    }
}

/// The name becomes a folder, so it may lead nowhere else.
fn is_plain(name: &str) -> bool {
    let is_plain = |byte: u8| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
    };
    !name.is_empty() && name.len() <= 64 && name.bytes().all(is_plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_read_from_the_named_file_and_never_shown() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("vast_api_key");
        std::fs::write(&file, "  s3cret-key\n").expect("written");
        let login = Login::new("default".to_owned(), Some(file.clone()));
        let key = login.key().expect("a key");
        assert_eq!(key.header(), "Bearer s3cret-key");
        assert!(!format!("{login:?} {key:?}").contains("s3cret"));
        assert_eq!(key.hidden_in("bad key s3cret-key"), "bad key (hidden)");
        // The new key counts once the old one was refused.
        std::fs::write(&file, "another").expect("written");
        assert_eq!(login.key().expect("kept").header(), "Bearer s3cret-key");
        login.forget();
        assert_eq!(login.key().expect("new").header(), "Bearer another");
        for wrong in ["", " \n", "two\nlines", "with space", "\u{e9}"] {
            std::fs::write(&file, wrong).expect("written");
            login.forget();
            let failure = login.key().expect_err(wrong);
            assert_eq!(failure.kind, FailureKind::NoLogin);
            assert!(failure.fix.is_some());
        }
    }

    #[test]
    fn a_name_that_leads_elsewhere_and_a_test_without_a_file_have_no_login() {
        for profile in ["../x", "", "a/b", "A", "default"] {
            let failure = Login::new(profile.to_owned(), None).key();
            assert_eq!(failure.expect_err(profile).kind, FailureKind::NoLogin);
        }
    }
}
