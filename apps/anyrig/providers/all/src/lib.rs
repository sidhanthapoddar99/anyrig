//! The list of providers. Only the program's own faces use it, so nothing else ever learns a provider's
//! name.

use std::path::Path;

use anyrig_base::clock::{Clock, SystemClock};
use anyrig_provider_contract::Provider;
use anyrig_types::cause::{Cause, Refusal};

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
#[cfg(feature = "aws")]
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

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

/// The rights that a login needs at a provider, as that provider takes them, and no more than those.
pub fn policy(name: &str) -> Option<&'static str> {
    #[cfg(feature = "aws")]
    if name == anyrig_aws::NAME {
        return Some(anyrig_aws::POLICY);
    }
    #[cfg(feature = "google-colab")]
    if name == anyrig_google_colab::NAME {
        return Some(anyrig_google_colab::POLICY);
    }
    let _ = name;
    None
}

/// The clock that the whole program goes by. It is the computer's own. Only a home with a fake cloud or with a
/// stand-in for a real one has another, because the servers there live by its time, which a test moves.
#[cfg_attr(not(feature = "fake"), allow(unused_variables))]
pub fn clock(home: &Path) -> Box<dyn Clock> {
    // Only a test puts a stand-in there. The fake cloud is there as soon as somebody has asked for it, as a clean-up
    // does, so it comes second.
    #[cfg(feature = "fake")]
    if anyrig_google_colab_stand_in::StandIn::is_at(home) {
        return Box::new(anyrig_google_colab_stand_in::SharedClock::at(home));
    }
    #[cfg(feature = "fake")]
    if anyrig_fake::Fake::is_at(home) {
        return Box::new(anyrig_fake::Fake::at(home));
    }
    Box::new(SystemClock)
}

/// Opens the provider `name` with the login `profile` of its own config. `client` is the file of the person's own OAuth
/// client, for the ones whose sign-in goes through one. In `home` a real one keeps nothing
/// but its public price list, and among the locks what it has to know after a crash, and never a login. The fake
/// one keeps its cloud there.
#[allow(
    unused_variables,
    reason = "a program without any provider uses none of them"
)]
pub fn open(
    name: &str,
    profile: &str,
    client: Option<&Path>,
    home: &Path,
) -> Result<Box<dyn Provider>, Refusal> {
    #[cfg(feature = "fake")]
    if name == anyrig_fake::NAME {
        return Ok(Box::new(anyrig_fake::Fake::at(home)));
    }
    #[cfg(feature = "aws")]
    if name == anyrig_aws::NAME {
        return Ok(Box::new(anyrig_aws::Aws::new(anyrig_aws::Settings {
            profile: profile.to_owned(),
            logins: None,
            place: anyrig_aws::Place::Aws,
            prices: home.join("prices"),
            renewing: home.join("locks").join("aws-sign-in.lock"),
            clock: clock(home),
            patience: PATIENCE,
        })));
    }
    #[cfg(feature = "google-cloud")]
    if name == anyrig_google_cloud::NAME {
        return anyrig_google_cloud::open(anyrig_google_cloud::Settings {
            profile: profile.to_owned(),
            place: anyrig_http::Place::Real,
            home: home.to_owned(),
            clock: clock(home),
        });
    }
    #[cfg(feature = "azure")]
    if name == anyrig_azure::NAME {
        return anyrig_azure::open(anyrig_azure::Settings {
            profile: profile.to_owned(),
            place: anyrig_http::Place::Real,
            home: home.to_owned(),
            clock: clock(home),
        });
    }
    #[cfg(feature = "vast-ai")]
    if name == anyrig_vast_ai::NAME {
        return anyrig_vast_ai::open(anyrig_vast_ai::Settings {
            profile: profile.to_owned(),
            place: anyrig_http::Place::Real,
            home: home.to_owned(),
            clock: clock(home),
        });
    }
    #[cfg(feature = "akash")]
    if name == anyrig_akash::NAME {
        return anyrig_akash::open(anyrig_akash::Settings {
            profile: profile.to_owned(),
            place: anyrig_http::Place::Real,
            home: home.to_owned(),
            clock: clock(home),
        });
    }
    #[cfg(feature = "google-colab")]
    if name == anyrig_google_colab::NAME {
        let (place, programs) = colab_of(home);
        return anyrig_google_colab::open(anyrig_google_colab::Settings {
            profile: profile.to_owned(),
            // Without one it is looked for beside the folder of gcloud that the profile names.
            client_file: client.map(Path::to_owned),
            programs,
            place,
            home: home.to_owned(),
            clock: clock(home),
        });
    }
    #[cfg(feature = "own-servers")]
    if name == anyrig_own_servers::NAME {
        return anyrig_own_servers::open(anyrig_own_servers::Settings {
            profile: profile.to_owned(),
            place: anyrig_http::Place::Real,
            home: home.to_owned(),
            clock: clock(home),
        });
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

/// Where Google Colab answers, and the programs with the login there. A build for tests knows a stand-in that a test
/// opened in this home, and otherwise it reaches nobody.
#[cfg(feature = "google-colab")]
#[cfg_attr(not(feature = "fake"), allow(unused_variables))]
fn colab_of(home: &Path) -> (anyrig_http::Place, anyrig_google_colab::Programs) {
    #[cfg(feature = "fake")]
    if anyrig_google_colab_stand_in::StandIn::is_at(home) {
        use anyrig_google_colab_stand_in::StandIn;

        let [gcloud, colab] = StandIn::programs_at(home).map(Some);
        let place = anyrig_http::Place::At(StandIn::at(home));
        return (place, anyrig_google_colab::Programs { gcloud, colab });
    }
    (
        anyrig_http::Place::Real,
        anyrig_google_colab::Programs::default(),
    )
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
        let home = Path::new("/nonexistent");
        let refusal = open("aws", "work", None, home).err().expect("refused");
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
        let aws = open("aws", "work", None, Path::new("/nonexistent"));
        let aws = aws.as_ref().map(|aws| (aws.name(), aws.profile()));
        assert_eq!(aws.map_err(|why| &why.message), Ok(("aws", Some("work"))));
    }
}
