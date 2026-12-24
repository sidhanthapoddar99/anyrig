//! This computer's identity: a key pair made once with the home. Every record names the node that owns
//! it, so the identity exists before the first record. The private key never leaves the computer.

use anyrig_types::{
    cause::{Cause, Refusal},
    id::NodeId,
};
use ed25519_dalek::SigningKey;
use sha2::{Digest, Sha256};

use crate::{computer, files, home::Home, random};

#[derive(Debug)]
pub struct Node {
    pub id: NodeId,
    /// Set when the home seems to have been copied here from another computer. Two computers with one
    /// identity would each believe they own the other's servers.
    pub warning: Option<String>,
}

impl Node {
    /// Reads this computer's identity, and makes it on the first use.
    pub fn load(home: &Home) -> Result<Self, Refusal> {
        let _lock = home.setup_lock()?;
        let key_file = home.node().join("key");
        let mark_file = home.node().join("computer");
        let mark = computer::mark();
        let Some(key) = files::read_private(&key_file)? else {
            let key = SigningKey::from_bytes(&random::bytes()?);
            // The mark goes first: a crash between the two then leaves no key, and the next run makes both.
            if let Some(mark) = &mark {
                files::write_private(&mark_file, mark.as_bytes())?;
            }
            files::write_private(&key_file, key.as_bytes())?;
            return Ok(Self {
                id: id_of(&key),
                warning: None,
            });
        };
        let key: [u8; 32] = key.try_into().map_err(|_| {
            Refusal::new(
                Cause::Home,
                format!("{} is damaged", key_file.display()),
                "Put it back from a copy. Without it this computer cannot prove which records are its own",
            )
        })?;
        let warning = match (files::read_private(&mark_file)?, mark) {
            (Some(old), Some(new)) if old != new.as_bytes() => Some(format!(
                "{} was made on another computer. Two computers must not share one identity. Give this \
                 computer a home of its own, or remove {} here if the other computer is gone",
                home.root().display(),
                mark_file.display(),
            )),
            _ => None,
        };
        Ok(Self {
            id: id_of(&SigningKey::from_bytes(&key)),
            warning,
        })
    }
}

fn id_of(key: &SigningKey) -> NodeId {
    NodeId::from_key_hash(&Sha256::digest(key.verifying_key().as_bytes()).into())
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt, thread};

    use super::*;

    #[test]
    fn keeps_one_identity() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let ids: Vec<_> = thread::scope(|scope| {
            let runs: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| Node::load(&home).expect("a node").id))
                .collect();
            runs.into_iter()
                .map(|run| run.join().expect("no panic"))
                .collect()
        });
        assert!(
            ids.iter().all(|id| *id == ids[0]),
            "eight first runs at once make one key"
        );
        let mode = fs::metadata(home.node().join("key"))
            .expect("a key")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn warns_about_a_copied_home() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        assert_eq!(Node::load(&home).expect("a node").warning, None);
        files::write_private(&home.node().join("computer"), b"another computer").expect("written");
        if computer::mark().is_some() {
            let warning = Node::load(&home)
                .expect("it still opens")
                .warning
                .expect("a warning");
            assert!(warning.contains("another computer"));
        }
    }

    #[test]
    fn refuses_a_damaged_or_open_key() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        Node::load(&home).expect("a node");
        let key = home.node().join("key");
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).expect("chmod");
        assert_eq!(
            Node::load(&home).expect_err("others can read it").fix,
            format!("chmod 600 {}", key.display())
        );
        files::write_private(&key, b"short").expect("written");
        assert_eq!(Node::load(&home).expect_err("damaged").cause, Cause::Home);
    }
}
