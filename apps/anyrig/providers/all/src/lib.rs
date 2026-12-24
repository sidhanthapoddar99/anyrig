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
    #[cfg(feature = "fake")]
    anyrig_fake::NAME,
];

/// What people call a provider.
pub fn title(name: &str) -> &str {
    match name {
        "aws" => "Amazon Web Services",
        "google-cloud" => "Google Cloud",
        "azure" => "Microsoft Azure",
        "akash" => "Akash Network",
        "vast-ai" => "Vast.ai",
        "google-colab" => "Google Colab",
        other => other,
    }
}

/// Whether this version can use the provider `name`.
pub fn is_built(name: &str) -> bool {
    #[cfg(feature = "fake")]
    if name == anyrig_fake::NAME {
        return true;
    }
    let _ = name;
    false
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

/// Opens the provider `name`. `home` is where the fake one keeps its cloud; a real one keeps nothing
/// there.
#[cfg_attr(not(feature = "fake"), allow(unused_variables))]
pub fn open(name: &str, home: &Path) -> Result<Box<dyn Provider>, Refusal> {
    #[cfg(feature = "fake")]
    if name == anyrig_fake::NAME {
        return Ok(Box::new(anyrig_fake::Fake::at(home)));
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
