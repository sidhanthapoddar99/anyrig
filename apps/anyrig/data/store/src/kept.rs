//! What only a kept thing has beside its record: its sizes over time, the files that went into a bucket, the copies
//! to and from it, and the pieces of a file that is not whole yet.

use std::collections::BTreeMap;

use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    kept::Size,
    money::Usd,
    record::{Body, Record},
};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use self::out::{Out, copied};
use crate::{Change, Records, Row, Store, failed};

mod out;

impl Change<'_> {
    /// Remembers how large it was at that moment.
    pub fn put_size(&self, id: &RecordId, size: Size) -> Result<(), Refusal> {
        // A size above this is more than any provider holds, and the largest number still counts too much
        // rather than too little.
        let bytes = i64::try_from(size.bytes).unwrap_or(i64::MAX);
        self.transaction
            .execute(
                "INSERT INTO kept_sizes (id, at, bytes) VALUES (?1, ?2, ?3)
                 ON CONFLICT (id, at) DO UPDATE SET bytes = max(bytes, excluded.bytes)",
                params![id.as_str(), size.at.as_millisecond(), bytes],
            )
            .map_err(|e| failed("could not keep a size", &e))?;
        Ok(())
    }
}

/// What the copies that have not ended yet can still add to each bucket, and the saves of the jobs that are open.
fn coming(connection: &Connection) -> Result<BTreeMap<String, u64>, Refusal> {
    let read = || -> rusqlite::Result<Vec<(String, i64)>> {
        let mut query = connection.prepare(
            "SELECT bucket, adds FROM kept_copies WHERE ended_at IS NULL
             UNION ALL SELECT bucket, adds FROM saves_coming",
        )?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    };
    let mut coming = BTreeMap::<String, u64>::new();
    for (bucket, adds) in read().map_err(|e| failed("could not be read", &e))? {
        let sum = coming.entry(bucket).or_default();
        // The table holds none below 0.
        *sum = sum.saturating_add(u64::try_from(adds).unwrap_or(u64::MAX));
    }
    Ok(coming)
}

fn add_coming(record: &mut Record, coming: &BTreeMap<String, u64>) {
    if let Body::Kept(kept) = &mut record.body {
        kept.coming = coming.get(record.id.as_str()).copied().unwrap_or(0);
    }
}

/// More than any cap, for a sum that cannot be counted.
const MOST: Usd = Usd::from_micros(u64::MAX);

/// The table holds none below 0.
fn usd(micros: i64) -> Usd {
    u64::try_from(micros).map_or(MOST, Usd::from_micros)
}

/// One record with what its copies can still add, or have cost it.
pub(crate) fn with_copies(
    connection: &Connection,
    mut row: Option<Row>,
) -> Result<Option<Row>, Refusal> {
    if let Some(Row::Sound(record)) = &mut row {
        match record.body {
            Body::Kept(_) => add_coming(record, &coming(connection)?),
            Body::Server(_) => Out::read(connection)?.add_to(record),
            _ => {}
        }
    }
    Ok(row)
}

/// Puts the sizes and the traffic beside the records that they belong to, into each bucket what is coming, and into
/// each server what its copies have cost.
pub(crate) fn with_sizes(
    connection: &Connection,
    mut records: Records,
) -> Result<Records, Refusal> {
    let out = Out::read(connection)?;
    for record in &mut records.sound {
        out.add_to(record);
    }
    if records.sound.iter().all(|record| record.kept().is_none()) {
        return Ok(records);
    }
    let coming = coming(connection)?;
    for record in &mut records.sound {
        add_coming(record, &coming);
    }
    let read = || -> rusqlite::Result<Vec<(String, i64, i64)>> {
        let mut query =
            connection.prepare("SELECT id, at, bytes FROM kept_sizes ORDER BY id, at")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        rows.collect()
    };
    for (id, at, bytes) in read().map_err(|e| failed("could not be read", &e))? {
        // A time or an ID that is none would drop a size and with it a cost, so it is an error.
        let wrong = || Refusal::internal(format!("The size of {id} cannot be read"));
        let size = Size {
            at: Timestamp::from_millisecond(at).map_err(|_| wrong())?,
            bytes: u64::try_from(bytes).map_err(|_| wrong())?,
        };
        let id: RecordId = id.parse().map_err(|_| wrong())?;
        if records.know(&id) {
            records.sizes.entry(id).or_default().push(size);
        }
    }
    sent(connection, &mut records)?;
    Ok(records)
}

/// Puts beside each bucket what the traffic of its copies cost, and when.
fn sent(connection: &Connection, records: &mut Records) -> Result<(), Refusal> {
    let read = || -> rusqlite::Result<Vec<(String, i64, i64)>> {
        let mut query = connection.prepare(
            "SELECT bucket, started_at, bucket_sent FROM kept_copies WHERE bucket_sent > 0 ORDER BY started_at",
        )?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        rows.collect()
    };
    for (bucket, at, micros) in read().map_err(|e| failed("could not be read", &e))? {
        let wrong = || Refusal::internal(format!("A copy of {bucket} cannot be read"));
        let at = Timestamp::from_millisecond(at).map_err(|_| wrong())?;
        let id: RecordId = bucket.parse().map_err(|_| wrong())?;
        if records.know(&id) {
            records.sent.entry(id).or_default().push((at, usd(micros)));
        }
    }
    Ok(())
}

/// A file that this computer put into a bucket, as the provider listed it right after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownFile {
    pub key: String,
    pub bytes: u64,
    pub changed_at: Timestamp,
    pub sha256: String,
    /// The server whose word the hash is. Nothing when this computer sent the file, or when the provider took it only
    /// with this hash. A server that somebody broke into can say anything, so its word counts for its own files.
    pub by: Option<RecordId>,
}

impl KnownFile {
    /// Whether the file in the bucket is still the one that was put there. The database keeps a time in
    /// milliseconds.
    pub fn is_still(&self, bytes: u64, changed_at: Option<Timestamp>) -> bool {
        let at = changed_at.map(Timestamp::as_millisecond);
        self.bytes == bytes && at == Some(self.changed_at.as_millisecond())
    }
}

/// What the traffic of a copy costs each side. Nothing where it is free, and also where nobody knows its price.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    /// What left the bucket, which the bucket's account pays.
    pub bucket: Usd,
    /// What left the server, which the server's account pays.
    pub server: Usd,
}

/// One copy to or from a bucket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BucketCopy {
    pub id: RecordId,
    pub bucket: RecordId,
    /// The server on its other side. Nothing for this computer.
    pub server: Option<RecordId>,
    pub from: String,
    pub to: String,
    pub files: Option<u64>,
    pub bytes: Option<u64>,
    /// What it can add to the bucket. It counts there until the copy has ended.
    pub adds: u64,
    /// What its traffic costs at most. It counts from the beginning, whatever became of the copy.
    pub sent: Sent,
    /// Whether all of it arrived. Nothing while nobody has seen how it ended.
    pub is_whole: Option<bool>,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
}

/// The pieces of a large file that the provider holds. They bill until they are one file or somebody drops them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pieces {
    /// The copy that sends them.
    pub copy: RecordId,
    pub bucket: RecordId,
    pub key: String,
    /// The provider's own name for them.
    pub id: String,
}

const WHOLE: &str = "whole";
const BROKEN: &str = "broken-off";

fn number(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl Change<'_> {
    pub fn put_file(&self, bucket: &RecordId, file: &KnownFile) -> Result<(), Refusal> {
        self.transaction
            .execute(
                "INSERT INTO kept_files (bucket, key, bytes, changed_at, sha256, by_server)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (bucket, key) DO UPDATE SET
                   bytes = excluded.bytes, changed_at = excluded.changed_at, sha256 = excluded.sha256,
                   by_server = excluded.by_server",
                params![
                    bucket.as_str(),
                    file.key,
                    number(file.bytes),
                    file.changed_at.as_millisecond(),
                    file.sha256,
                    file.by.as_ref().map(RecordId::as_str)
                ],
            )
            .map_err(|e| failed("could not remember a file", &e))?;
        Ok(())
    }

    /// Forgets the files of a bucket that is gone, and the pieces that went with it. No copy adds to it any more.
    pub fn forget_files(&self, bucket: &RecordId, now: Timestamp) -> Result<(), Refusal> {
        self.transaction
            .execute(
                "UPDATE kept_copies SET ended_at = ?2 WHERE bucket = ?1 AND ended_at IS NULL",
                params![bucket.as_str(), now.as_millisecond()],
            )
            .map_err(|e| failed("could not close the copies of a bucket", &e))?;
        for table in ["kept_files", "kept_pieces", "saves_coming"] {
            self.transaction
                .execute(
                    &format!("DELETE FROM {table} WHERE bucket = ?1"),
                    [bucket.as_str()],
                )
                .map_err(|e| failed("could not forget the files of a bucket", &e))?;
        }
        Ok(())
    }

    /// Remembers pieces that the provider holds now.
    pub fn put_pieces(&self, pieces: &Pieces) -> Result<(), Refusal> {
        self.transaction
            .execute(
                "INSERT OR REPLACE INTO kept_pieces (copy, bucket, key, id) VALUES (?1, ?2, ?3, ?4)",
                params![pieces.copy.as_str(), pieces.bucket.as_str(), pieces.key, pieces.id],
            )
            .map_err(|e| failed("could not remember the pieces of a file", &e))?;
        Ok(())
    }

    /// Forgets pieces that are one file by now, or that the provider has dropped.
    pub fn forget_pieces(&self, pieces: &Pieces) -> Result<(), Refusal> {
        self.transaction
            .execute(
                "DELETE FROM kept_pieces WHERE bucket = ?1 AND key = ?2 AND id = ?3",
                params![pieces.bucket.as_str(), pieces.key, pieces.id],
            )
            .map_err(|e| failed("could not forget the pieces of a file", &e))?;
        Ok(())
    }

    /// Writes down how much the saves of a job can still add to this bucket, and gives what stood there before. With
    /// nothing no more come.
    pub fn put_saves_coming(
        &self,
        bucket: &RecordId,
        job: &RecordId,
        adds: Option<u64>,
    ) -> Result<u64, Refusal> {
        let both = params![bucket.as_str(), job.as_str()];
        let write = || -> rusqlite::Result<i64> {
            let before = "SELECT adds FROM saves_coming WHERE bucket = ?1 AND job = ?2";
            let before = self.transaction.query_row(before, both, |row| row.get(0));
            let before = before.optional()?.unwrap_or(0);
            let drop = "DELETE FROM saves_coming WHERE bucket = ?1 AND job = ?2";
            self.transaction.execute(drop, both)?;
            if let Some(adds) = adds {
                self.transaction.execute(
                    "INSERT INTO saves_coming (bucket, job, adds) VALUES (?1, ?2, ?3)",
                    params![bucket.as_str(), job.as_str(), number(adds)],
                )?;
            }
            Ok(before)
        };
        let before = write().map_err(|e| failed("could not keep what a job can save", &e))?;
        Ok(u64::try_from(before).unwrap_or(0))
    }

    pub fn put_copy(&self, copy: &BucketCopy) -> Result<(), Refusal> {
        let outcome = copy
            .is_whole
            .map(|whole| if whole { WHOLE } else { BROKEN });
        self.transaction
            .execute(
                "INSERT INTO kept_copies (id, bucket, server, source, target, files, bytes, adds, outcome,
                                          started_at, ended_at, bucket_sent, server_sent)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT (id) DO UPDATE SET
                   files = excluded.files, bytes = excluded.bytes, adds = excluded.adds,
                   outcome = excluded.outcome, ended_at = excluded.ended_at,
                   bucket_sent = excluded.bucket_sent, server_sent = excluded.server_sent",
                params![
                    copy.id.as_str(),
                    copy.bucket.as_str(),
                    copy.server.as_ref().map(RecordId::as_str),
                    copy.from,
                    copy.to,
                    copy.files.map(number),
                    copy.bytes.map(number),
                    number(copy.adds),
                    outcome,
                    copy.started_at.as_millisecond(),
                    copy.ended_at.map(Timestamp::as_millisecond),
                    number(copy.sent.bucket.micros()),
                    number(copy.sent.server.micros()),
                ],
            )
            .map_err(|e| failed("could not keep a copy", &e))?;
        Ok(())
    }
}

impl Store {
    /// What the copies into buckets have cost this server in traffic until now.
    pub fn copied(&self, server: &RecordId) -> Result<Usd, Refusal> {
        let its = copied(&self.connection)?;
        Ok(its.get(server.as_str()).copied().unwrap_or_default())
    }

    /// What this computer knows of the files that it put into this bucket, by their keys.
    pub fn known_files(&self, bucket: &RecordId) -> Result<BTreeMap<String, KnownFile>, Refusal> {
        let read = || -> rusqlite::Result<Vec<Option<KnownFile>>> {
            let mut query = self.connection.prepare(
                "SELECT key, bytes, changed_at, sha256, by_server FROM kept_files WHERE bucket = ?1",
            )?;
            let rows = query.query_map([bucket.as_str()], |row| {
                let by: Option<String> = row.get(4)?;
                // Whose word it is cannot be read, so it is nobody's.
                let Ok(by) = by.map(|id| id.parse()).transpose() else {
                    return Ok(None);
                };
                Ok(Some(KnownFile {
                    key: row.get(0)?,
                    // What cannot be read fits no file, so that file counts as another one.
                    bytes: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(u64::MAX),
                    changed_at: Timestamp::from_millisecond(row.get(2)?).unwrap_or(Timestamp::MIN),
                    sha256: row.get(3)?,
                    by,
                }))
            })?;
            rows.collect()
        };
        let all = read().map_err(|e| failed("could not be read", &e))?;
        Ok(all
            .into_iter()
            .flatten()
            .map(|file| (file.key.clone(), file))
            .collect())
    }

    /// The copies to and from this bucket, newest first.
    pub fn bucket_copies(&self, bucket: &RecordId) -> Result<Vec<BucketCopy>, Refusal> {
        self.copies_by("bucket", Some(bucket))
    }

    /// The copies between a bucket and this server, or any server when none is named. The newest comes first.
    pub fn server_copies(&self, server: Option<&RecordId>) -> Result<Vec<BucketCopy>, Refusal> {
        self.copies_by("server", server)
    }

    /// Those whose `side` is this one. Without one, all that have such a side.
    fn copies_by(&self, side: &str, its: Option<&RecordId>) -> Result<Vec<BucketCopy>, Refusal> {
        let time = |millis: i64| Timestamp::from_millisecond(millis).unwrap_or(Timestamp::MIN);
        let size = |value: Option<i64>| value.and_then(|value| u64::try_from(value).ok());
        let which = if its.is_some() {
            "= ?1"
        } else {
            "IS NOT NULL AND ?1 IS NULL"
        };
        let read = || -> rusqlite::Result<Vec<Option<BucketCopy>>> {
            let mut query = self.connection.prepare(&format!(
                "SELECT id, server, source, target, files, bytes, adds, outcome, started_at, ended_at, bucket,
                        bucket_sent, server_sent
                 FROM kept_copies WHERE {side} {which} ORDER BY started_at DESC, id DESC",
            ))?;
            let rows = query.query_map([its.map(RecordId::as_str)], |row| {
                let (id, bucket): (String, String) = (row.get(0)?, row.get(10)?);
                let (Ok(id), Ok(bucket)) = (id.parse(), bucket.parse()) else {
                    return Ok(None);
                };
                let server: Option<String> = row.get(1)?;
                let outcome: Option<String> = row.get(7)?;
                Ok(Some(BucketCopy {
                    id,
                    bucket,
                    server: server.and_then(|id| id.parse().ok()),
                    from: row.get(2)?,
                    to: row.get(3)?,
                    files: size(row.get(4)?),
                    bytes: size(row.get(5)?),
                    adds: u64::try_from(row.get::<_, i64>(6)?).unwrap_or(u64::MAX),
                    sent: Sent {
                        bucket: usd(row.get(11)?),
                        server: usd(row.get(12)?),
                    },
                    is_whole: outcome.map(|word| word == WHOLE),
                    started_at: time(row.get(8)?),
                    ended_at: row.get::<_, Option<i64>>(9)?.map(time),
                }))
            })?;
            rows.collect()
        };
        let all = read().map_err(|e| failed("could not be read", &e))?;
        Ok(all.into_iter().flatten().collect())
    }

    /// The pieces that lie in this bucket and belong to no whole file.
    pub fn pieces_in(&self, bucket: &RecordId) -> Result<Vec<Pieces>, Refusal> {
        let read = || -> rusqlite::Result<Vec<(String, String, String)>> {
            let mut query = self
                .connection
                .prepare("SELECT copy, key, id FROM kept_pieces WHERE bucket = ?1")?;
            let rows = query.query_map([bucket.as_str()], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?;
            rows.collect()
        };
        let all = read().map_err(|e| failed("could not be read", &e))?;
        let all = all.into_iter().map(|(copy, key, id)| {
            // One that is left out would bill and nobody would hear of it, so it is an error.
            let wrong = |_| Refusal::internal(format!("The pieces {id} name no copy: {copy}"));
            Ok(Pieces {
                copy: copy.parse().map_err(wrong)?,
                bucket: bucket.clone(),
                key,
                id,
            })
        });
        all.collect()
    }
}
