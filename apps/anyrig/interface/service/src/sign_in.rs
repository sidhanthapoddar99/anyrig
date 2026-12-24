//! Only the person who started the service may use it. Every other user of this computer can reach
//! 127.0.0.1 too, so the address alone proves nothing.
//!
//! `anyrig serve` prints a link with a key that works once. The page trades it for a token and sends that
//! with every request. The token is never a cookie, because a browser sends a cookie of 127.0.0.1 to every
//! port of this computer, also to one that another user has opened.

use std::{
    fmt::Write,
    sync::{Mutex, PoisonError},
};

use anyrig_base::{files, home::Home, random};
use anyrig_types::cause::{Cause, Refusal};

pub struct SignIn {
    token: String,
    /// The key in the link, until somebody used it.
    once: Mutex<Option<String>>,
}

impl SignIn {
    /// Gives the key for the link too. The token stays the same over restarts, so an open page goes on.
    pub fn open(home: &Home) -> Result<(Self, String), Refusal> {
        let path = home.web_token();
        let _lock = home.setup_lock()?;
        let token = match files::read_private(&path)? {
            Some(bytes) if bytes.len() == 32 => bytes,
            _ => {
                let new = random::bytes::<32>()?;
                files::write_private(&path, &new)?;
                new.to_vec()
            }
        };
        let key = text(&random::bytes::<32>()?);
        let sign_in = Self {
            token: text(&token),
            once: Mutex::new(Some(key.clone())),
        };
        Ok((sign_in, key))
    }

    /// The token, for the key in the link. The key is used up with it. A wrong key leaves it as it is, or
    /// anyone could keep the person out.
    pub(crate) fn enter(&self, key: &str) -> Result<String, Refusal> {
        let mut once = self.once.lock().unwrap_or_else(PoisonError::into_inner);
        if once.as_deref().is_some_and(|right| same(right, key)) {
            *once = None;
            return Ok(self.token.clone());
        }
        Err(Refusal::new(
            Cause::NotAllowed,
            "This link was used already, or it is an old one",
            "Start the service again and open the link it prints: anyrig serve",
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
            "Open the link that anyrig serve prints",
        ))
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
