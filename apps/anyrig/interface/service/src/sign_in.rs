//! Only the person who started the service may use it. Every other user of this computer can reach
//! 127.0.0.1 too, so the address alone proves nothing.
//!
//! `anyrig serve` prints a link with a key that works once, and `anyrig web` opens the browser with one. The
//! page trades it for a token and sends that with every request. The token is never a cookie, because a browser
//! sends a cookie of 127.0.0.1 to every port of this computer, also to one that another user has opened.
//!
//! A page that is still open goes on asking the port after the service has stopped, and another user may
//! listen there by then. So a token is worth nothing once its service has stopped: each start makes a new
//! one and keeps it in memory. Only the program that an update puts in this one's place gets it.

use std::{
    fmt::Write,
    fs,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use anyrig_base::{files, home::Home, random};
use anyrig_types::cause::{Cause, Refusal};
use serde::{Deserialize, Serialize};

/// How long the link works. It may stay in a log or in the window of a terminal for much longer.
const LINK_WORKS: Duration = Duration::from_mins(15);

pub struct SignIn {
    token: String,
    /// The key in the link, until somebody used it.
    once: Mutex<Option<Key>>,
}

struct Key {
    text: String,
    until: Instant,
}

/// What a service leaves for the program that takes its place in the same process.
#[derive(Serialize, Deserialize)]
pub struct HandedOver {
    /// The port that the pages know.
    pub port: u16,
    token: String,
    /// Whether the link was used. A new one is of no use then.
    entered: bool,
}

impl HandedOver {
    /// Reads what this very process left before its program was replaced, and deletes it. The process ID
    /// stays the same then, so a start in any other process finds nothing.
    pub fn take(home: &Home) -> Option<Self> {
        let path = home.web_sign_in(std::process::id());
        let bytes = files::read_private(&path).ok()??;
        fs::remove_file(&path).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Deletes it again, when no program took this one's place after all.
    pub fn forget(home: &Home) {
        let _ = fs::remove_file(home.web_sign_in(std::process::id()));
    }
}

impl SignIn {
    /// Gives the key for the link too. A page that is signed in already goes on with what was handed over,
    /// and then there is no new key.
    pub fn open(before: Option<HandedOver>) -> Result<(Self, Option<String>), Refusal> {
        let (token, entered) = match before {
            Some(before) => (before.token, before.entered),
            None => (text(&random::bytes::<32>()?), false),
        };
        let sign_in = Self {
            token,
            once: Mutex::new(None),
        };
        let key = if entered {
            None
        } else {
            Some(sign_in.another_key()?)
        };
        Ok((sign_in, key))
    }

    /// A new key for one more browser. The one before it works no longer.
    pub fn another_key(&self) -> Result<String, Refusal> {
        let key = text(&random::bytes::<32>()?);
        *self.once() = Some(Key {
            text: key.clone(),
            until: Instant::now() + LINK_WORKS,
        });
        Ok(key)
    }

    /// Whether a key still waits for its browser.
    pub fn waits(&self) -> bool {
        let once = self.once();
        once.as_ref().is_some_and(|key| Instant::now() < key.until)
    }

    /// Leaves the token for the program that takes this one's place. It goes through a private file and not
    /// through the environment, because every program that anyrig starts gets a copy of that.
    pub fn hand_over(&self, home: &Home, port: u16) -> Result<(), Refusal> {
        let left = HandedOver {
            port,
            token: self.token.clone(),
            entered: self.once().is_none(),
        };
        let bytes = serde_json::to_vec(&left)
            .map_err(|e| Refusal::internal(format!("The sign-in could not be kept: {e}")))?;
        files::write_private(&home.web_sign_in(std::process::id()), &bytes)
    }

    /// The token, for the key in the link. The key is used up with it. A wrong key leaves it as it is, or
    /// anyone could keep the person out.
    pub(crate) fn enter(&self, key: &str, now: Instant) -> Result<String, Refusal> {
        let mut once = self.once();
        let why = match &*once {
            Some(right) if !same(&right.text, key) => "This link is an old one",
            Some(right) if now >= right.until => {
                "This link is too old. A link works for 15 minutes"
            }
            Some(_) => {
                *once = None;
                return Ok(self.token.clone());
            }
            None => "This link was used already, or it is an old one",
        };
        Err(Refusal::new(
            Cause::NotAllowed,
            why,
            "Open the page again: anyrig web",
        ))
    }

    /// `header` is what the request says in `Authorization`.
    pub(crate) fn check(&self, header: Option<&str>) -> Result<(), Refusal> {
        let token = header.and_then(|header| header.strip_prefix("Bearer "));
        if token.is_some_and(|token| same(&self.token, token)) {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::NotAllowed,
            "This page is not signed in",
            "Open the page again: anyrig web",
        ))
    }

    #[cfg(test)]
    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    fn once(&self) -> MutexGuard<'_, Option<Key>> {
        self.once.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn text(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Looks at every byte, so the time it takes says nothing about where the two differ.
fn same(right: &str, given: &str) -> bool {
    right.len() == given.len()
        && right
            .bytes()
            .zip(given.bytes())
            .fold(0, |differs, (a, b)| differs | (a ^ b))
            == 0
}
