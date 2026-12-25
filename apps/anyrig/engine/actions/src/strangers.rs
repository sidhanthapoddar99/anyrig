//! Work on a machine that belongs to a stranger. Its owner can read everything on it, so a person hears that
//! before the first copy of a folder goes there. The question comes once for each folder and provider, because
//! one that comes every time is answered without being read. No setting switches it off for all.

use std::{fs, path::Path};

use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
};

use crate::Engine;

/// Said before a start there.
pub const NOTE: &str = "a machine of a stranger, who can read every file and every command on it";

/// The question that has to be answered before this folder goes there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    /// The folder as it is kept with the yes. Nothing when its name is no text, and then nothing is kept.
    folder: Option<String>,
    provider: String,
}

impl Engine {
    /// Whether the machines behind this login belong to strangers.
    pub fn is_strangers(&self, provider: &str, profile: &str) -> Result<bool, Refusal> {
        Ok(self.provider(provider, profile)?.is_strangers_machine())
    }

    /// What to ask before files of this folder go to the server of this record. Nothing when the machine is no
    /// stranger's, or when the person has agreed to it before.
    pub fn before_copy(&self, record: &Record, from: &Path) -> Result<Option<Question>, Refusal> {
        let account = &record.account;
        if !self.is_strangers(&account.provider, &account.profile)? {
            return Ok(None);
        }
        // The real folder, so that a link or another way to write it is not another one.
        let folder = fs::canonicalize(from).ok();
        let folder = folder.and_then(|folder| Some(folder.to_str()?.to_owned()));
        if let Some(folder) = &folder
            && self.store.may_go_to_strangers(folder, &account.provider)?
        {
            return Ok(None);
        }
        let text = format!(
            "This machine belongs to somebody at {} whom you do not know. They can read every file and every \
             command there. Send this folder?",
            self.title(&account.provider)
        );
        Ok(Some(Question {
            text,
            folder,
            provider: account.provider.clone(),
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

/// The refusal for a program, which has nobody to answer.
pub fn nobody_agreed(command: &str) -> Refusal {
    Refusal::new(
        Cause::NotOptedIn,
        "The machine belongs to a stranger, and nobody has agreed yet that this folder may go there. Nothing was \
         sent",
        format!("Run it once by hand and answer the question: {command}"),
    )
}
