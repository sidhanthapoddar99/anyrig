//! The list of providers. Only the program's own faces use it, so nothing else ever learns a provider's
//! name.

mod polite;

use std::{path::Path, time::Duration};

use anyrig_base::{
    clock::{Clock, SystemClock},
    home::Home,
    pace::Pace,
};
use anyrig_provider_contract::Provider;
use anyrig_types::cause::{Cause, Refusal};
use polite::Polite;

#[cfg(all(feature = "fake", not(debug_assertions)))]
compile_error!("The fake provider is for tests only, and this is a release build");

/// The names an account in the config may use. A name stands here before its provider is built, so that
/// a config can be written once.
pub const NAMES: &[&str] = &[
    "aws",
    "google-cloud",
    "azure",
    "akash",
    "vast-ai",
    "google-colab",
    "ssh",
    #[cfg(feature = "fake")]
    anyrig_fake::NAME,
];

/// How long one request is asked again while a provider says that there are too many.
#[cfg_attr(
    not(any(feature = "aws", feature = "vast-ai", feature = "fake")),
    expect(dead_code)
)]
const PATIENCE: Duration = Duration::from_secs(if HAS_FAKE { 2 } else { 60 });

/// How long a provider may take to say how one server stands. The fake one answers at once or never.
pub const ANSWER: Duration = Duration::from_secs(if HAS_FAKE { 5 } else { 30 });

/// Whether this program holds the fake provider, which only a program for tests does.
pub const HAS_FAKE: bool = cfg!(feature = "fake");

/// What people call a provider.
pub fn title(name: &str) -> &str {
    match name {
        "aws" => "Amazon Web Services",
        "google-cloud" => "Google Cloud",
        "azure" => "Microsoft Azure",
        "akash" => "Akash Network",
        "vast-ai" => "Vast.ai",
        "google-colab" => "Google Colab",
        "ssh" => "Your own servers",
        other => other,
    }
}

/// Whether this version can use the provider `name`.
#[allow(
    clippy::match_like_matches_macro,
    reason = "every arm says yes only in a build with all of them"
)]
pub fn is_built(name: &str) -> bool {
    #[cfg(feature = "fake")]
    if name == anyrig_fake::NAME {
        return true;
    }
    match name {
        "aws" => cfg!(feature = "aws"),
        "google-cloud" => cfg!(feature = "google-cloud"),
        "azure" => cfg!(feature = "azure"),
        "akash" => cfg!(feature = "akash"),
        "vast-ai" => cfg!(feature = "vast-ai"),
        "google-colab" => cfg!(feature = "google-colab"),
        "ssh" => cfg!(feature = "own-servers"),
        _ => false,
    }
}

/// Whether a person has started and ended a server there with anyrig, on a real account. Until then only a
/// stand-in has answered it.
pub const fn is_tried(_name: &str) -> bool {
    false
}

/// The rights that a login needs at a provider, as that provider takes them, and no more than those. What it needs
/// for a further part comes under the name of that part, such as `aws/buckets`.
pub fn policy(name: &str) -> Option<&'static str> {
    #[cfg(feature = "aws")]
    {
        if name == anyrig_aws::NAME {
            return Some(anyrig_aws::POLICY);
        }
        if let Some((anyrig_aws::NAME, part)) = name.split_once('/') {
            let mut parts = anyrig_aws::POLICIES.iter();
            let found = parts.find(|(name, _, _)| *name == part);
            return found.map(|(_, _, policy)| *policy);
        }
    }
    #[cfg(feature = "google-cloud")]
    if name == anyrig_google_cloud::NAME {
        return Some(anyrig_google_cloud::POLICY);
    }
    #[cfg(feature = "azure")]
    if name == anyrig_azure::NAME {
        return Some(anyrig_azure::ROLE);
    }
    #[cfg(feature = "vast-ai")]
    if name == anyrig_vast_ai::NAME {
        return Some(anyrig_vast_ai::RIGHTS);
    }
    let _ = name;
    None
}

/// The clock that the whole program goes by. It is the computer's own. Only a home with a fake cloud has
/// another one, because the servers in that cloud live by its time, which a test moves.
#[cfg_attr(not(feature = "fake"), allow(unused_variables))]
pub fn clock(home: &Path) -> Box<dyn Clock> {
    #[cfg(feature = "fake")]
    if anyrig_fake::Fake::is_at(home) {
        return Box::new(anyrig_fake::Fake::at(home));
    }
    Box::new(SystemClock)
}

/// Opens the provider `name` with the login `profile` of its own config. In `home` a real one keeps its public
/// price list, and the fake one keeps its cloud there. Whichever it is, it is asked politely.
pub fn open(name: &str, profile: &str, home: &Home) -> Result<Box<dyn Provider>, Refusal> {
    let (inner, patience) = alone(name, profile, home)?;
    Ok(Box::new(Polite {
        inner,
        pace: Pace::of(home, name, profile),
        patience,
    }))
}

/// The provider as it is, and how long a call is to be made again for it.
#[allow(
    unused_variables,
    reason = "a program without any provider uses neither"
)]
fn alone(name: &str, profile: &str, home: &Home) -> Result<(Box<dyn Provider>, Duration), Refusal> {
    #[cfg(feature = "fake")]
    if name == anyrig_fake::NAME {
        return Ok((
            Box::new(anyrig_fake::Fake::at(home.root()).with_login(profile)),
            PATIENCE,
        ));
    }
    #[cfg(feature = "aws")]
    if name == anyrig_aws::NAME {
        let aws = anyrig_aws::Aws::new(anyrig_aws::Settings {
            profile: profile.to_owned(),
            logins: None,
            place: anyrig_http::Place::Real,
            prices: home.prices(),
            renewing: home.lock("aws-sign-in"),
            clock: clock(home.root()),
            patience: PATIENCE,
            pace: Some(Pace::of(home, name, profile)),
        });
        // It makes its calls again by itself, because it knows more of them than whether they were too many.
        return Ok((Box::new(aws), Duration::ZERO));
    }
    #[cfg(feature = "google-cloud")]
    if name == anyrig_google_cloud::NAME {
        let provider = anyrig_google_cloud::open(anyrig_google_cloud::Settings {
            profile: profile.to_owned(),
            place: anyrig_http::Place::Real,
            home: home.root().to_owned(),
            clock: clock(home.root()),
        })?;
        // It makes its calls again by itself.
        return Ok((provider, Duration::ZERO));
    }
    #[cfg(feature = "azure")]
    if name == anyrig_azure::NAME {
        let provider = anyrig_azure::open(anyrig_azure::Settings {
            profile: profile.to_owned(),
            place: anyrig_http::Place::Real,
            home: home.root().to_owned(),
            clock: clock(home.root()),
            az: None,
        })?;
        // It makes its calls again by itself.
        return Ok((provider, Duration::ZERO));
    }
    #[cfg(feature = "vast-ai")]
    if name == anyrig_vast_ai::NAME {
        let provider = anyrig_vast_ai::open(anyrig_vast_ai::Settings {
            profile: profile.to_owned(),
            key_file: None,
            place: anyrig_http::Place::Real,
            only_data_centers: false,
            clock: clock(home.root()),
            patience: PATIENCE,
        })?;
        // It makes its calls again by itself.
        return Ok((provider, Duration::ZERO));
    }
    #[cfg(feature = "akash")]
    if name == anyrig_akash::NAME {
        let provider = anyrig_akash::open(anyrig_akash::Settings {
            profile: profile.to_owned(),
            place: anyrig_http::Place::Real,
            home: home.root().to_owned(),
            clock: clock(home.root()),
        })?;
        // It makes its calls again by itself.
        return Ok((provider, Duration::ZERO));
    }
    #[cfg(feature = "google-colab")]
    if name == anyrig_google_colab::NAME {
        let provider = anyrig_google_colab::open(anyrig_google_colab::Settings {
            profile: profile.to_owned(),
            place: anyrig_http::Place::Real,
            home: home.root().to_owned(),
            clock: clock(home.root()),
        })?;
        return Ok((provider, PATIENCE));
    }
    #[cfg(feature = "own-servers")]
    if name == anyrig_own_servers::NAME {
        let provider = anyrig_own_servers::open(anyrig_own_servers::Settings {
            profile: profile.to_owned(),
            place: anyrig_http::Place::Real,
            home: home.root().to_owned(),
            clock: clock(home.root()),
        })?;
        return Ok((provider, PATIENCE));
    }
    Err(Refusal::new(
        Cause::Unsupported,
        format!(
            "{} is not built into anyrig yet, so nothing can be started there",
            title(name)
        ),
        "Update anyrig when a version with it is out: anyrig update",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A release has no provider before it was proved on a real account.
    #[cfg(not(feature = "aws"))]
    #[test]
    fn without_the_feature_there_is_no_aws() {
        assert!(!is_built("aws"));
        assert_eq!(policy("aws"), None);
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let refusal = open("aws", "work", &home).err().expect("refused");
        assert_eq!(refusal.cause, Cause::Unsupported);
        assert_eq!(
            refusal.message,
            "Amazon Web Services is not built into anyrig yet, so nothing can be started there"
        );
    }

    /// Opening it reads no login and asks nobody.
    #[cfg(feature = "aws")]
    #[test]
    fn with_the_feature_aws_can_be_opened() {
        assert!(is_built("aws") && policy("aws").is_some());
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let aws = open("aws", "work", &home);
        let aws = aws.as_ref().map(|aws| (aws.name(), aws.profile()));
        assert_eq!(aws.map_err(|why| &why.message), Ok(("aws", Some("work"))));
    }

    /// Opening it starts no gcloud, reads no login and asks nobody.
    #[cfg(feature = "google-cloud")]
    #[test]
    fn with_the_feature_google_cloud_can_be_opened() {
        assert!(is_built("google-cloud") && policy("google-cloud").is_some());
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let google = open("google-cloud", "work", &home);
        let google = google
            .as_ref()
            .map(|google| (google.name(), google.profile()));
        let google = google.map_err(|why| &why.message);
        assert_eq!(google, Ok(("google-cloud", Some("work"))));
    }
}
