//! The list of providers. Only the program's own faces use it, so nothing else ever learns a provider's
//! name.

use std::path::Path;

use anyrig_provider_contract::Provider;
use anyrig_types::cause::{Cause, Refusal};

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
        format!("This version of anyrig cannot use {name} yet"),
        "Update anyrig when a version with it is out: anyrig update",
    ))
}
