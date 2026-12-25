//! The data of a start: the engine's boot text, unread, with a small first part of our own before it.
//!
//! Google's program on the server makes new ssh host keys at the first boot, unless a file says that it must
//! not. Then no first connection would find the key that anyrig gave. The first part writes that file. It runs
//! early in cloud-init, before that program starts.

use std::fmt::Write;

use anyrig_provider_contract::{Failure, FailureKind};
use base64::{Engine, prelude::BASE64_STANDARD};
use sha2::{Digest, Sha256};

/// The most that Google takes for one value.
const MOST: usize = 256_000;

const KEEP_KEYS: &str = "\
#cloud-boothook
#!/bin/sh
file=/etc/default/instance_configs.cfg
if grep -qs '^\\[InstanceSetup\\]' \"$file\"; then
  sed -i -e '/^[[:space:]]*set_host_keys[[:space:]]*=/d' \\
    -e 's/^\\[InstanceSetup\\].*/&\\nset_host_keys = false/' \"$file\"
else
  printf '\\n[InstanceSetup]\\nset_host_keys = false\\n' >> \"$file\"
fi
";

/// Two parts in one MIME text. cloud-init runs the first and reads the second as it always would. The second goes
/// in base64, because cloud-init reads such a text as plain ASCII and would change every other letter.
pub(crate) fn wrapped(boot: &str) -> Result<String, Failure> {
    let line = format!("anyrig-{}", hex(&Sha256::digest(boot.as_bytes())[..16]));
    // No letter of base64 is a `-`, so the line between the parts never stands in the text itself.
    let coded = BASE64_STANDARD.encode(boot);
    let coded = coded.as_bytes().chunks(76).map(String::from_utf8_lossy);
    let coded = coded.collect::<Vec<_>>().join("\n");
    let text = format!(
        "Content-Type: multipart/mixed; boundary=\"{line}\"\n\
         MIME-Version: 1.0\n\n\
         --{line}\n\
         Content-Type: text/cloud-boothook; charset=\"utf-8\"\n\
         MIME-Version: 1.0\n\
         Content-Transfer-Encoding: 7bit\n\n\
         {KEEP_KEYS}\n\
         --{line}\n\
         Content-Type: text/cloud-config; charset=\"utf-8\"\n\
         MIME-Version: 1.0\n\
         Content-Transfer-Encoding: base64\n\n\
         {coded}\n\
         --{line}--\n"
    );
    if text.len() > MOST {
        let why = format!(
            "The boot text has {} bytes, and Google takes {MOST}",
            text.len()
        );
        return Err(Failure::new(FailureKind::Unsupported, why));
    }
    Ok(text)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// A request ID that is the same for the same thing, in every program: a UUID of version 8 made of a hash.
/// Google does what carries one only once, however often it arrives.
pub(crate) fn request_id(about: &str) -> String {
    let hash = Sha256::digest(about.as_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash[..16]);
    bytes[6] = bytes[6] & 0x0f | 0x80;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex = hex(&bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boot_text_comes_out_again_byte_for_byte() {
        let boot = "#cloud-config\nruncmd:\n  - echo \"ü\"\n\n";
        let text = wrapped(boot).expect("it fits");
        let line = text.split('"').nth(1).expect("a line between the parts");
        let last = text
            .split(&format!("--{line}\n"))
            .nth(2)
            .expect("two parts");
        let (_, body) = last.split_once("\n\n").expect("its head");
        let coded = body
            .strip_suffix(&format!("\n--{line}--\n"))
            .expect("its end");
        let again = BASE64_STANDARD
            .decode(coded.replace('\n', ""))
            .expect("base64");
        assert_eq!(String::from_utf8(again).as_deref(), Ok(boot));
        assert!(wrapped(&"x".repeat(MOST)).is_err());
    }

    #[test]
    fn the_same_start_has_the_same_request() {
        let id = request_id("anyrig/a/b");
        assert_eq!(id, request_id("anyrig/a/b"));
        assert_ne!(id, request_id("anyrig/a/c"));
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "8");
    }
}
