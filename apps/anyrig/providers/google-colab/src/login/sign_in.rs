//! What a person does at a terminal, once: make an OAuth client of their own, sign in with it through gcloud, and
//! name a project. anyrig shows each command and runs none of them by itself.

use std::path::PathBuf;

use anyrig_provider_contract::{Failure, FailureKind, link::SignIn};

use crate::login::Login;

/// What the login may do: say who it is, use a project, and use Colab.
const SCOPES: &str = "openid,https://www.googleapis.com/auth/userinfo.email,\
                      https://www.googleapis.com/auth/cloud-platform,\
                      https://www.googleapis.com/auth/colaboratory";

/// Where a person turns Colab's API on for a project.
const API_PAGE: &str = "https://console.cloud.google.com/apis/library/colaboratory.googleapis.com";

impl Login {
    /// The file of the person's own OAuth client. Without one in the settings it is looked for beside gcloud's
    /// folder. gcloud reads it. anyrig takes the public ID of the client from it, and nothing else.
    pub(crate) fn client(&self) -> Result<PathBuf, Failure> {
        if let Some(file) = &self.client_file {
            return Ok(file.clone());
        }
        if cfg!(any(test, feature = "only-here")) {
            let why = "This build is for tests, and no test named an OAuth client for it";
            return Err(
                Failure::new(FailureKind::NotSetUp, why).with_fix("Name one in the settings")
            );
        }
        let folder = match self.folder()? {
            Some(folder) => folder,
            None => self
                .home
                .clone()
                .unwrap_or_default()
                .join(".config")
                .join("gcloud"),
        };
        Ok(folder.with_added_extension("client.json"))
    }

    /// What a person has to do, once, before the sign-in can start. `None` when it can.
    pub(crate) fn lacks_client(&self) -> Option<Failure> {
        let file = match self.client() {
            Ok(file) if file.is_file() => return None,
            Ok(file) => file,
            Err(why) => return Some(why),
        };
        let why = "The Google Colab account has no OAuth client of its own yet";
        Some(Failure::new(FailureKind::NotSetUp, why).with_fix(format!(
            "In your own Google Cloud project, open APIs & Services, then Clients, and make a client of the type \
             Desktop app. Save its file as {}. On the page Audience, look at the publishing status: in Testing \
             the login ends after 7 days. Then sign in with it, also when gcloud has a login already, because an \
             older one belongs to the client of another program: {}",
            file.display(),
            self.command_to_log_in()
        )))
    }

    /// gcloud's own sign-in, for a person at a terminal. `None` while something is missing for it, and
    /// [`Login::token`] then refuses with what it is.
    pub(crate) fn sign_in(&self) -> Option<SignIn> {
        if self.lacks_client().is_some() {
            return None;
        }
        let folder = self.folder().ok()?;
        Some(SignIn {
            program: self.gcloud().ok()?,
            args: self.sign_in_words().ok()?,
            env: folder
                .map(|folder| ("CLOUDSDK_CONFIG".to_owned(), folder.display().to_string()))
                .into_iter()
                .collect(),
        })
    }

    fn sign_in_words(&self) -> Result<Vec<String>, Failure> {
        Ok(vec![
            "auth".to_owned(),
            "application-default".to_owned(),
            "login".to_owned(),
            format!("--client-id-file={}", self.client()?.display()),
            format!("--scopes={SCOPES}"),
        ])
    }

    /// A command of gcloud as a person types it, in the folder of this profile.
    pub(crate) fn command(&self, words: &str) -> String {
        match self.folder() {
            Ok(Some(folder)) => {
                let folder = word(&folder.display().to_string());
                format!("CLOUDSDK_CONFIG={folder} gcloud {words}")
            }
            _ => format!("gcloud {words}"),
        }
    }

    /// What a person does when the login is missing or has run out.
    pub(crate) fn how_to_log_in(&self) -> String {
        if let Some(lacks) = self.lacks_client() {
            return lacks.fix.unwrap_or(lacks.message);
        }
        format!("Sign in again: {}", self.command_to_log_in())
    }

    pub(crate) fn command_to_log_in(&self) -> String {
        let words = self.sign_in_words().unwrap_or_default();
        let words: Vec<_> = words.iter().map(|one| word(one)).collect();
        self.command(&words.join(" "))
    }

    /// Both steps that make a project ready, because Google's refusal does not always say which is missing. gcloud
    /// could turn the API on too, but only with a second login that nothing else here needs, so a page does it.
    pub(crate) fn how_to_set_up(&self) -> String {
        let (project, page) = match self.project.get() {
            Some(project) => (word(project), format!("{API_PAGE}?project={project}")),
            None => ("<project>".to_owned(), API_PAGE.to_owned()),
        };
        format!(
            "Name your project: {}. Then turn Colab's API on for it, on {page}",
            self.command(&format!("config set project {project}"))
        )
    }
}

/// A word of a command that a person can copy into a shell.
pub(crate) fn word(text: &str) -> String {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_./:=,@%+".contains(&byte);
    if !text.is_empty() && text.bytes().all(is_plain) {
        return text.to_owned();
    }
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_rights_names_each_scope_of_the_sign_in() {
        let rights: serde_json::Value = serde_json::from_str(crate::POLICY).expect("JSON");
        let named = rights["scopes"].as_object().expect("the scopes");
        let mut named: Vec<_> = named.keys().map(String::as_str).collect();
        let mut asked: Vec<_> = SCOPES.split(',').collect();
        named.sort_unstable();
        asked.sort_unstable();
        assert_eq!(named, asked);
    }

    #[test]
    fn a_path_with_a_space_is_one_word() {
        assert_eq!(word("/home/a/client.json"), "/home/a/client.json");
        assert_eq!(word("/home/a b/it's"), r"'/home/a b/it'\''s'");
    }
}
