//! What has to outlive this program, in small files among anyrig's locks: a start that is not finished, a sign
//! of a block, and a card that Colab had none of. No login stands in any of them.
//!
//! Colab itself keeps nothing of that. It has no tags, and an open request can end unseen.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use anyrig_base::{files, lock::Lock};
use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::cause::Refusal;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::google::runtime::Spec;

/// How long one program waits for another one that is changing the same note. That takes a moment.
const MOMENT: Duration = Duration::from_secs(5);
/// After this long no session of a start can be there any more: a lost one counts as possible for a day, and none
/// lives longer than another day.
const OLD: SignedDuration = SignedDuration::from_hours(7 * 24);
const START: &str = "start";

pub(crate) struct Notes {
    folder: PathBuf,
}

/// A start whose session has not proved itself yet. It is written before Google is asked, and it stays until the
/// start is finished or its session is certainly gone, because without it nobody could tell whose the session is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Started {
    pub(crate) asked_at: Timestamp,
    /// When anyrig first heard that Google made the session. Until then the request can still be on its way.
    pub(crate) made_at: Option<Timestamp>,
    pub(crate) server_type: String,
    /// The machine that was asked for, to compare it with what came.
    pub(crate) spec: Spec,
}

/// Until when a card is not asked for again.
pub(crate) type Pauses = BTreeMap<String, Timestamp>;

/// A sign that Google may have blocked the account. No program takes it away by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Block {
    pub(crate) at: Timestamp,
    /// Google's own words.
    pub(crate) why: String,
    /// When the last one came, if there were more. It makes the note another one, so that nobody lifts a sign that
    /// they have not seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) again: Option<Timestamp>,
}

/// The note about a block as it stands there.
pub(crate) struct Sign {
    /// `None` when it is damaged. It stops every start all the same.
    pub(crate) block: Option<Block>,
    /// What tells this note from any other one.
    pub(crate) mark: String,
}

impl Notes {
    pub(crate) fn new(home: &Path) -> Self {
        Self {
            folder: home.join("locks"),
        }
    }

    /// The end of each name is the one that a home knows of its locks, so that they go with the home.
    fn path(&self, what: &str, whose: &str) -> PathBuf {
        self.folder
            .join(format!("google-colab-{what}-{whose}.lock"))
    }

    fn of_start(&self, id: &str) -> PathBuf {
        self.path(START, id)
    }

    /// Google's ID of the account stands in no file name, because names are shown and copied around.
    fn of_account(&self, what: &str, owner: &str) -> PathBuf {
        self.path(what, &hash(owner.as_bytes()))
    }

    /// Held for as long as a start looks and asks, so that two of them never both find the account free.
    /// `None` when another program holds it.
    pub(crate) fn one_start(&self, owner: &str) -> Result<Option<Lock>, Failure> {
        files::private_folder(&self.folder).map_err(home)?;
        Lock::try_take(&self.of_account("starting", owner)).map_err(home)
    }

    pub(crate) fn start(&self, id: &str) -> Result<Option<Started>, Failure> {
        read(&self.of_start(id))
    }

    pub(crate) fn write_start(&self, id: &str, started: &Started) -> Result<(), Failure> {
        files::private_folder(&self.folder).map_err(home)?;
        self.remove_old(started.asked_at);
        write(&self.of_start(id), started)
    }

    /// Removes the notes of starts that never came. Nobody can say of one of them "this was the last look", so
    /// only their age does it. A file that cannot be read or removed stays, which costs nothing.
    fn remove_old(&self, now: Timestamp) {
        let own = self.of_start("");
        let begin = own.file_stem().and_then(|name| name.to_str());
        let Some((begin, entries)) = begin.zip(fs::read_dir(&self.folder).ok()) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().and_then(|name| name.to_str());
            if !name.is_some_and(|name| name.starts_with(begin)) {
                continue;
            }
            let started: Option<Started> = read(&path).ok().flatten();
            if started.is_some_and(|started| now.duration_since(started.asked_at) > OLD) {
                let _ = files::remove(&path);
            }
        }
    }

    /// Google made the session, so its request is over.
    pub(crate) fn saw(&self, id: &str, now: Timestamp) -> Result<(), Failure> {
        match self.start(id)? {
            Some(started) if started.made_at.is_none() => self.write_start(
                id,
                &Started {
                    made_at: Some(now),
                    ..started
                },
            ),
            _ => Ok(()),
        }
    }

    pub(crate) fn forget_start(&self, id: &str) -> Result<(), Failure> {
        files::remove(&self.of_start(id)).map_err(home)
    }

    fn of_block(&self, owner: &str) -> PathBuf {
        self.of_account("block", owner)
    }

    pub(crate) fn sign(&self, owner: &str) -> Result<Option<Sign>, Failure> {
        let bytes = files::read_private(&self.of_block(owner)).map_err(home)?;
        Ok(bytes.map(|bytes| Sign {
            block: serde_json::from_slice(&bytes).ok(),
            mark: hash(&bytes),
        }))
    }

    /// The first sign stays, because it says since when the account stands still, and a later one is added to it.
    pub(crate) async fn write_block(&self, owner: &str, block: &Block) -> Result<(), Failure> {
        files::private_folder(&self.folder).map_err(home)?;
        // Without the turn it is written all the same. A sign that is lost is worse than one that a person lifts
        // twice.
        let _lock = self.change(owner).await;
        let block = match self.sign(owner)? {
            None => block.clone(),
            Some(sign) => match sign.block {
                Some(first) => Block {
                    again: Some(block.at),
                    ..first
                },
                // One that cannot be read stops every start as well.
                None => return Ok(()),
            },
        };
        write(&self.of_block(owner), &block)
    }

    /// Takes the note away when it is still this one. False when it is another one by now.
    pub(crate) async fn remove_block(&self, owner: &str, mark: &str) -> Result<bool, Failure> {
        files::private_folder(&self.folder).map_err(home)?;
        let _lock = self.change(owner).await?;
        match self.sign(owner)? {
            Some(sign) if sign.mark != mark => Ok(false),
            Some(_) => files::remove(&self.of_block(owner))
                .map(|()| true)
                .map_err(home),
            None => Ok(true),
        }
    }

    /// The turn to change a note about this account.
    async fn change(&self, owner: &str) -> Result<Lock, Failure> {
        let lock = self.of_account("changing", owner);
        let lock = Lock::wait_for(&lock, MOMENT).await.map_err(home)?;
        lock.ok_or_else(|| {
            let why = "Another anyrig holds the note about the Google Colab account";
            Failure::new(FailureKind::Unreachable, why).with_fix("Wait a moment, then try again")
        })
    }

    pub(crate) fn pauses(&self, owner: &str) -> Result<Pauses, Failure> {
        Ok(read(&self.of_account("pauses", owner))?.unwrap_or_default())
    }

    /// Changes the pauses of the account, and nobody else changes them meanwhile.
    pub(crate) async fn change_pauses(
        &self,
        owner: &str,
        change: impl FnOnce(&mut Pauses) + Send,
    ) -> Result<(), Failure> {
        files::private_folder(&self.folder).map_err(home)?;
        let _lock = self.change(owner).await?;
        let mut pauses = self.pauses(owner)?;
        change(&mut pauses);
        write(&self.of_account("pauses", owner), &pauses)
    }
}

/// `None` when there is no such note. One that cannot be read is an error, because it can say that nothing may
/// start.
fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, Failure> {
    let Some(bytes) = files::read_private(path).map_err(home)? else {
        return Ok(None);
    };
    let read = serde_json::from_slice(&bytes);
    read.map(Some).map_err(|why| {
        let shown = path.display();
        let why = format!("anyrig's own note {shown} is damaged: {why}");
        Failure::new(FailureKind::NotSetUp, why).with_fix(format!(
            "Look at your account on https://colab.research.google.com, then delete the file: rm {shown}"
        ))
    })
}

/// Enough of it to tell one from another.
fn hash(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

fn write<T: Serialize>(path: &Path, note: &T) -> Result<(), Failure> {
    let bytes = serde_json::to_vec(note)
        .map_err(|why| Failure::new(FailureKind::NotSetUp, why.to_string()))?;
    files::write_private(path, &bytes).map_err(home)
}

/// A refusal of the home folder, as a failure of the start that needs it.
fn home(refusal: Refusal) -> Failure {
    Failure::new(FailureKind::NotSetUp, refusal.message).with_fix(refusal.fix)
}
