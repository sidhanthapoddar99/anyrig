//! The two files in which AWS's own tools keep their profiles.

use std::{collections::HashMap, fs, io, path::Path};

use anyrig_provider_contract::{Failure, FailureKind};
use ring::digest;

use super::{Logins, no_login, sso::SignIn, word};
use crate::sign::{Keys, Secret, hex};

/// Where a profile gets its keys from.
#[derive(Debug)]
pub(super) enum Source {
    Keys(Keys),
    SignIn(SignIn),
}

/// Ways to log in that AWS's tools know and anyrig does not.
const OTHERS: [&str; 6] = [
    "role_arn",
    "credential_process",
    "web_identity_token_file",
    "credential_source",
    "source_profile",
    "login_session",
];

type Section = HashMap<String, String>;

pub(super) fn read(logins: &Logins, profile: &str) -> Result<Source, Failure> {
    let config = sections(&logins.config)?;
    let mut credentials = sections(&logins.credentials)?;
    let name = if profile == "default" {
        profile.to_owned()
    } else {
        format!("profile {profile}")
    };
    let (own, keys) = (config.get(&name), credentials.remove(profile));
    let set_up = format!(
        "Set it up with AWS's own tool: aws configure sso --profile {}",
        word(profile)
    );
    if own.is_none() && keys.is_none() {
        return Err(no_login(
            format!("AWS's own files have no profile {profile:?}"),
            set_up,
        ));
    }
    let own = own.cloned().unwrap_or_default();
    if let Some(sign_in) = sign_in(logins, &config, &own, profile)? {
        return Ok(Source::SignIn(sign_in));
    }
    let keys = keys.unwrap_or_default();
    // The file with the keys comes first, as with AWS's own tools.
    let value = |name: &str| keys.get(name).or_else(|| own.get(name)).cloned();
    if let (Some(id), Some(secret)) = (value("aws_access_key_id"), value("aws_secret_access_key")) {
        return Ok(Source::Keys(Keys {
            id,
            secret: Secret(secret),
            token: value("aws_session_token").map(Secret),
        }));
    }
    let other = OTHERS.iter().find(|name| own.contains_key(**name));
    Err(match other {
        Some(other) => Failure::new(
            FailureKind::Unsupported,
            format!("Profile {profile:?} logs in with {other}, and anyrig cannot do that yet"),
        )
        .with_fix("Use a profile with IAM Identity Center or with an access key"),
        None => no_login(format!("Profile {profile:?} has no login"), set_up),
    })
}

/// The sign-in through IAM Identity Center, when this profile has one.
fn sign_in(
    logins: &Logins,
    config: &HashMap<String, Section>,
    own: &Section,
    profile: &str,
) -> Result<Option<SignIn>, Failure> {
    let session = own.get("sso_session");
    if session.is_none() && !own.contains_key("sso_start_url") {
        return Ok(None);
    }
    let shared = session.and_then(|name| config.get(&format!("sso-session {name}")));
    let from = if session.is_some() { shared } else { Some(own) };
    let get = |section: Option<&Section>, name: &str| {
        let value = section.and_then(|section| section.get(name)).cloned();
        value.ok_or_else(|| {
            no_login(
                format!("Profile {profile:?} uses IAM Identity Center, and its {name} is missing"),
                format!(
                    "Set it up again: aws configure sso --profile {}",
                    word(profile)
                ),
            )
        })
    };
    let start = get(from, "sso_start_url")?;
    // AWS's tools name the file by the session, and by the address before there were sessions.
    let named_by = session.unwrap_or(&start);
    let file = digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, named_by.as_bytes());
    Ok(Some(SignIn {
        region: get(from, "sso_region")?,
        account: get(Some(own), "sso_account_id")?,
        role: get(Some(own), "sso_role_name")?,
        file: logins.sign_ins.join(format!("{}.json", hex(file.as_ref()))),
    }))
}

/// The sections of such a file. One that does not exist has none.
fn sections(path: &Path) -> Result<HashMap<String, Section>, Failure> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(no_login(
                format!("{} cannot be read: {e}", path.display()),
                format!("Look at who may read it: ls -l {}", path.display()),
            ));
        }
    };
    let mut all: HashMap<String, Section> = HashMap::new();
    let mut name = None;
    for line in text.lines() {
        // An indented line belongs to a setting with parts of its own, and none of those is about a login.
        if line.starts_with([' ', '\t', '#', ';']) {
            continue;
        }
        if let Some(section) = line.strip_prefix('[') {
            let section = section.split(']').next().unwrap_or_default();
            let words: Vec<_> = section.split_whitespace().collect();
            let section = words.join(" ");
            all.entry(section.clone()).or_default();
            name = Some(section);
        } else if let (Some(name), Some((key, value))) = (&name, line.split_once('=')) {
            let value = value.split(" #").next().unwrap_or_default().trim();
            let section = all.entry(name.clone()).or_default();
            section.insert(key.trim().to_ascii_lowercase(), value.to_owned());
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_from(config: &str, credentials: &str, profile: &str) -> Result<Source, Failure> {
        let folder = tempfile::tempdir().expect("a folder");
        let logins = Logins {
            config: folder.path().join("config"),
            credentials: folder.path().join("credentials"),
            sign_ins: folder.path().join("cache"),
        };
        fs::write(&logins.config, config).expect("written");
        if !credentials.is_empty() {
            fs::write(&logins.credentials, credentials).expect("written");
        }
        read(&logins, profile)
    }

    const CONFIG: &str = "\
# a comment
[default]
region = eu-central-1
s3 =
  aws_access_key_id = not-this
[profile work]
sso_session = company
sso_account_id = 111122223333
sso_role_name = Builder # the small one
[sso-session company]
sso_region=eu-west-1
sso_start_url = https://company.awsapps.com/start#/
[profile old]
sso_region = us-east-1
sso_start_url = https://old.awsapps.com/start
sso_account_id = 1
sso_role_name = r
[profile half]
sso_session = nowhere
sso_account_id = 1
sso_role_name = r
[profile role]
role_arn = arn:aws:iam::1:role/x
source_profile = default
";

    #[test]
    fn a_sign_in_is_found_with_its_file() {
        let Ok(Source::SignIn(new)) = read_from(CONFIG, "", "work") else {
            panic!("a sign-in");
        };
        assert_eq!(
            (new.region.as_str(), new.role.as_str()),
            ("eu-west-1", "Builder")
        );
        // The SHA-1 of `company`, as every tool of AWS names the file.
        let name = new.file.file_name().expect("a name");
        assert_eq!(
            name,
            "71b21161ffa1e6516bcc072aaf5ef38cbe85b511.json"
                .to_owned()
                .as_str()
        );
        let Ok(Source::SignIn(old)) = read_from(CONFIG, "", "old") else {
            panic!("a sign-in");
        };
        assert_ne!(old.file, new.file);
    }

    #[test]
    fn keys_come_from_their_own_file_first() {
        let config = "[profile a]\naws_access_key_id = B\naws_secret_access_key = b\n";
        for (credentials, id) in [
            ("", "B"),
            (
                "[a]\naws_access_key_id=A\naws_secret_access_key=a=/+\n",
                "A",
            ),
        ] {
            let Ok(Source::Keys(keys)) = read_from(config, credentials, "a") else {
                panic!("keys");
            };
            assert_eq!(keys.id, id);
        }
    }

    #[test]
    fn a_profile_without_a_login_is_refused_with_what_to_do() {
        for (profile, says) in [
            ("nobody", "no profile"),
            ("default", "no login"),
            ("half", "sso_start_url is missing"),
            ("role", "role_arn"),
        ] {
            let failure = read_from(CONFIG, "", profile).expect_err(profile);
            assert!(failure.message.contains(says), "{failure:?}");
            assert!(failure.fix.is_some());
        }
    }
}
