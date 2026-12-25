//! A person's own servers.

use std::path::PathBuf;

use anyrig_base::clock::Clock;
use anyrig_http::Place;
use anyrig_provider_contract::Provider;
use anyrig_types::cause::{Cause, Refusal};

pub const NAME: &str = "ssh";

/// How to reach one account.
pub struct Settings {
    /// The name of the login in the provider's own files.
    pub profile: String,
    pub place: Place,
    /// anyrig's home. Only public lists and locks go there, and never a login.
    pub home: PathBuf,
    pub clock: Box<dyn Clock>,
}

pub fn open(_settings: Settings) -> Result<Box<dyn Provider>, Refusal> {
    Err(Refusal::new(
        Cause::Unsupported,
        "A person's own servers is not built into anyrig yet, so nothing can be started there",
        "Update anyrig when a version with it is out: anyrig update",
    ))
}
