//! A mark of this computer, to notice a home that was copied to another one.

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

/// The computer's own ID, hashed, because the ID itself should not leave the system's own file. `None`
/// when the system gives none.
pub(crate) fn mark() -> Option<String> {
    let id = system_id()?;
    let hash = Sha256::digest(format!("anyrig computer {}", id.trim()));
    Some(hash.iter().take(16).fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    }))
}

#[cfg(target_os = "macos")]
fn system_id() -> Option<String> {
    let out = std::process::Command::new("/usr/sbin/ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let line = text.lines().find(|line| line.contains("IOPlatformUUID"))?;
    line.rsplit('"')
        .nth(1)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

#[cfg(not(target_os = "macos"))]
fn system_id() -> Option<String> {
    ["/etc/machine-id", "/var/lib/dbus/machine-id"]
        .into_iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .find(|id| !id.trim().is_empty())
}
