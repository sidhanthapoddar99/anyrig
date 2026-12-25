//! The record of a copy, from its first byte until somebody has seen how it ended.

use std::{fs, path::Path};

use anyrig_base::{files, home::Home, lock::Lock, random};
use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::Refusal,
    id::NodeId,
    record::{Body, Copy, CopyOutcome, Direction, RECORD_VERSION, Record},
    words::clean,
};
use jiff::{SignedDuration, Timestamp};

use super::pull;
use crate::Host;

/// A copy that has begun. Its lock says to every other anyrig that somebody is at work on it.
pub(crate) struct Begun {
    pub(crate) record: Record,
    _lock: Option<Lock>,
}

/// How much was copied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Size {
    pub(crate) files: u64,
    pub(crate) bytes: u64,
}

impl Host<'_> {
    /// A record for a copy that is about to begin. It is not written yet.
    pub(crate) fn plan_copy(
        &self,
        direction: Direction,
        from: String,
        to: String,
    ) -> Result<Record, Refusal> {
        let now = self.clock.now();
        // Two pushes in one moment still have an order, because commands run in the folder of the last one.
        let before = self.all_pushes()?.into_iter().next();
        let before = before.map(|(record, _)| record.created_at + SignedDuration::from_millis(1));
        let at = before.map_or(now, |before| before.max(now));
        let named = match direction {
            Direction::Push => &from,
            Direction::Pull => &to,
        };
        let name = Path::new(named).file_name().unwrap_or_default();
        Ok(Record {
            version: RECORD_VERSION,
            id: random::record_id(now)?,
            owner: self.node.clone(),
            requester: self.node.clone(),
            name: clean(&name.to_string_lossy()),
            description: String::new(),
            project: self.record.project.clone(),
            account: self.record.account.clone(),
            labels: self.record.labels.clone(),
            created_at: at,
            changed_at: at,
            body: Body::Copy(Copy {
                server: self.record.id.clone(),
                direction,
                from,
                to,
                files: None,
                bytes: None,
                outcome: None,
                ended_at: None,
                cleaned_at: None,
            }),
        })
    }

    pub(crate) fn begin_copy(&self, record: Record) -> Result<Begun, Refusal> {
        let lock = Lock::try_take(&self.home.lock(record.id.as_str()))?;
        self.store.write(|write| write.put(&record))?;
        Ok(Begun {
            record,
            _lock: lock,
        })
    }

    pub(crate) fn end_copy(
        &self,
        mut begun: Begun,
        outcome: CopyOutcome,
        size: Option<Size>,
    ) -> Result<Record, Refusal> {
        self.close_copy(&mut begun.record, outcome, size)?;
        Ok(begun.record)
    }

    pub(crate) fn close_copy(
        &self,
        record: &mut Record,
        outcome: CopyOutcome,
        size: Option<Size>,
    ) -> Result<(), Refusal> {
        let now = self.clock.now();
        close(self.home, self.store, record, (outcome, size), now)
    }

    /// The pushes to this server, the newest first, and whether each is still going on.
    fn all_pushes(&self) -> Result<Vec<(Record, Copy)>, Refusal> {
        let all = self.store.copies()?.sound.into_iter();
        let mut pushes: Vec<_> = all
            .filter_map(|record| match record.body.clone() {
                Body::Copy(copy)
                    if copy.direction == Direction::Push && copy.server == self.record.id =>
                {
                    Some((record, copy))
                }
                _ => None,
            })
            .collect();
        pushes.sort_by_key(|(record, _)| std::cmp::Reverse((record.created_at, record.id.clone())));
        Ok(pushes)
    }

    /// The pushes that count for where a command runs, the newest first. Once the folder of the last one was
    /// deleted there again, none counts any more, or commands would go on in the folder of an older project.
    pub(crate) fn pushes(&self) -> Result<Vec<(Record, Copy)>, Refusal> {
        let all = self.all_pushes()?.into_iter();
        Ok(all
            .take_while(|(_, copy)| copy.cleaned_at.is_none())
            .collect())
    }

    /// The pushes whose folder was not deleted there again, the newest first.
    pub(crate) fn pushes_that_stand(&self) -> Result<Vec<(Record, Copy)>, Refusal> {
        let mut all = self.all_pushes()?;
        all.retain(|(_, copy)| copy.cleaned_at.is_none());
        Ok(all)
    }

    /// When a copy was last changed whose record nobody can read. It may be a push to this server.
    pub(crate) fn damaged_copy(&self) -> Result<Option<Timestamp>, Refusal> {
        let damaged = self.store.copies()?.damaged.into_iter();
        Ok(damaged.map(|one| one.changed_at).max())
    }

    pub(crate) fn settle_copies(&self) -> Result<(), Refusal> {
        settle_copies(self.home, self.store, self.node, self.clock.now())
    }
}

/// Closes the copies whose anyrig died, whatever server they belong to, and removes what a pull has left here.
pub fn settle_copies(
    home: &Home,
    store: &Store,
    node: &NodeId,
    now: Timestamp,
) -> Result<(), Refusal> {
    for record in store.list(true)?.sound {
        if !matches!(record.body, Body::Copy(_)) || record.owner != *node {
            continue;
        }
        let Some(_lock) = Lock::try_take(&home.lock(record.id.as_str()))? else {
            continue;
        };
        // Read again under the lock, because its anyrig may just have finished.
        let row = store.get(&record.id)?;
        let Some(Row::Sound(mut record)) = row.filter(Row::is_open) else {
            files::remove(&home.lock(record.id.as_str()))?;
            continue;
        };
        if let Body::Copy(copy) = &record.body
            && copy.direction == Direction::Pull
        {
            // Its name has the ID of this record, so nothing but that pull has made it.
            let _ = fs::remove_dir_all(pull::beside(Path::new(&copy.to), &record.id));
        }
        close(home, store, &mut record, (CopyOutcome::NotKnown, None), now)?;
    }
    Ok(())
}

/// Writes down how a copy ended. The size is known only for a whole one.
fn close(
    home: &Home,
    store: &Store,
    record: &mut Record,
    (outcome, size): (CopyOutcome, Option<Size>),
    now: Timestamp,
) -> Result<(), Refusal> {
    let at = now.max(record.created_at);
    if let Body::Copy(copy) = &mut record.body {
        copy.outcome = Some(outcome);
        copy.ended_at = copy.ended_at.or(Some(at));
        copy.files = size.map(|size| size.files).or(copy.files);
        copy.bytes = size.map(|size| size.bytes).or(copy.bytes);
    }
    record.changed_at = at;
    store.write(|write| write.put(record))?;
    files::remove(&home.lock(record.id.as_str()))
}
