//! Work on a machine that belongs to a stranger. Its owner can read everything on it, so a person hears that
//! before the first copy of a folder goes there. The question comes once for each folder and provider, because
//! one that comes every time is answered without being read. No setting switches it off for all.

use std::{fs, path::Path};

use anyrig_types::{
    cause::{Cause, Refusal},
    own::OWN,
    record::Record,
    words::clean,
};

use crate::{Engine, Login};

/// Said before a start there.
pub const NOTE: &str = "a machine of a stranger, who can read every file and every command on it";

/// The question that has to be answered before this folder goes there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    /// The folder or the bucket as it is kept with the yes. Nothing when a folder's name is no text, and then nothing
    /// is kept.
    folder: Option<String>,
    provider: String,
}

impl Engine {
    /// Whether the machines behind this login belong to strangers. The person's own servers have no provider that
    /// could be asked, and do not.
    pub fn is_strangers(&self, provider: &str, profile: &str) -> Result<bool, Refusal> {
        Ok(provider != OWN && self.provider(provider, profile)?.is_strangers_machine())
    }

    /// What to ask before files of this folder go to a server of this login. Nothing when the machines there are no
    /// strangers', or when the person has agreed to it before.
    pub fn before_copy(&self, to: Login<'_>, from: &Path) -> Result<Option<Question>, Refusal> {
        if !self.is_strangers(to.provider, to.profile)? {
            return Ok(None);
        }
        // The real folder, so that a link or another way to write it is not another one.
        let folder = fs::canonicalize(from).ok();
        let folder = folder.and_then(|folder| Some(folder.to_str()?.to_owned()));
        self.unless_agreed(to, &from.to_string_lossy(), folder)
    }

    /// The same for the files of a bucket. A yes holds for the whole bucket.
    pub fn before_copy_of_bucket(
        &self,
        to: Login<'_>,
        bucket: &Record,
    ) -> Result<Option<Question>, Refusal> {
        if !self.is_strangers(to.provider, to.profile)? {
            return Ok(None);
        }
        // No folder here has such a name, because a real one begins with a slash.
        let key = format!("bucket:{}", bucket.id);
        self.unless_agreed(to, &format!("files of bucket {}", bucket.name), Some(key))
    }

    fn unless_agreed(
        &self,
        to: Login<'_>,
        what: &str,
        folder: Option<String>,
    ) -> Result<Option<Question>, Refusal> {
        if let Some(folder) = &folder
            && self.store.may_go_to_strangers(folder, to.provider)?
        {
            return Ok(None);
        }
        let text = format!(
            "A machine at {} belongs to somebody whom you do not know. They can read every file and every command \
             there. Send {} to it?",
            self.title(to.provider),
            clean(what)
        );
        Ok(Some(Question {
            text,
            folder,
            provider: to.provider.to_owned(),
        }))
    }

    /// Keeps the yes to this question.
    pub fn agreed(&self, question: &Question) -> Result<(), Refusal> {
        match &question.folder {
            Some(folder) => self
                .store
                .let_go_to_strangers(folder, &question.provider, self.now()),
            None => Ok(()),
        }
    }
}

/// The refusal for a program, which has nobody to answer. It says what did not happen, and how a person can answer.
pub fn nobody_agreed(otherwise: &str, by_hand: &str) -> Refusal {
    Refusal::new(
        Cause::NotOptedIn,
        format!(
            "The machine belongs to a stranger, and nobody has agreed yet that these files may go there, so \
             {otherwise}"
        ),
        format!("Run it once by hand and answer the question: {by_hand}"),
    )
}

#[cfg(test)]
mod tests {
    use anyrig_base::{files, home::Home};
    use anyrig_config::Config;
    use anyrig_fake::{Fake, Market};

    use super::*;
    use crate::testing::PROVIDERS;

    const TO: Login<'_> = Login {
        provider: "fake",
        profile: "p",
    };

    #[test]
    fn each_folder_is_asked_about_once_and_by_its_real_name() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        files::write_private(&home.config(), b"").expect("written");
        let config = Config::read(&home.config(), PROVIDERS.names).expect("a config");
        let engine = Engine::open(PROVIDERS, home.clone(), config).expect("an engine");
        let asks = |folder: &Path| engine.before_copy(TO, folder).expect("an answer");
        let work = dir.path().join("work");
        fs::create_dir(&work).expect("made");
        assert_eq!(asks(&work), None, "the machines are no strangers'");

        Fake::at(home.root()).be_a_market(Market::default());
        let question = asks(&work).expect("a question");
        assert!(
            question.text.contains(&work.display().to_string()),
            "{question:?}"
        );
        assert_eq!(
            asks(&work).as_ref(),
            Some(&question),
            "a question is no yes"
        );
        engine.agreed(&question).expect("kept");
        assert_eq!(asks(&work), None);
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&work, &link).expect("made");
        assert_eq!(asks(&link), None);
        assert!(asks(dir.path()).is_some(), "what lies around it is more");
    }
}
