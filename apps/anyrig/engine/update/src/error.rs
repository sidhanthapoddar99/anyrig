//! Why an update, a look or a removal did not happen. After any of them the installed program is as
//! it was.

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// What a person typed as a version is none.
    #[error("`{0}` is not a version such as 0.1.0")]
    NotAVersion(String),
    /// The releases were read, and none fits: no such version, or no file for this system.
    #[error("{0}")]
    NoRelease(String),
    /// The releases could not be read, so nothing is known about them: no network, a busy server, or
    /// no `curl`. Trying again later can help.
    #[error("{what} could not be read: {why}")]
    Unreadable { what: String, why: String },
    /// The download is not what the release promises: a wrong checksum, a wrong version, or a
    /// program that does not start here.
    #[error("{0}")]
    Mismatch(String),
    /// The folder or the program could not be changed.
    #[error("{0}")]
    NotPlaced(String),
}
