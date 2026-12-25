//! The records of fleets, pools and models: one row each, with the whole of it as JSON.

use anyrig_store::{Change, Shared, Store, refused};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};
use jiff::Timestamp;
use rusqlite::{ErrorCode, params};
use serde::{Serialize, de::DeserializeOwned};

/// Something that is kept here.
pub(crate) trait Thing: Serialize + DeserializeOwned {
    /// The word in the table's `kind` column.
    const KIND: &'static str;
    /// Where a person sees all of them.
    const LIST: &'static str;

    fn id(&self) -> &RecordId;
    fn name(&self) -> &str;
    fn is_open(&self) -> bool;
    fn changed_at(&self) -> Timestamp;

    /// The limit in dollars over all of its servers.
    fn limit(&self) -> Option<Shared> {
        None
    }
}

/// Why it ends, and behind that why its end does not succeed, for as long as it does not.
pub(crate) fn both(why: Option<&String>, not_ended: Option<&String>) -> Option<String> {
    let all: Vec<_> = why.into_iter().chain(not_ended).collect();
    let all: Vec<_> = all.iter().map(|one| one.trim_end_matches('.')).collect();
    (!all.is_empty()).then(|| all.join(". "))
}

/// One whose body cannot be read. Its servers are still found by their keys.
#[derive(Clone, Debug)]
pub(crate) struct Unread {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) why: String,
}

impl Unread {
    pub(crate) fn refusal(&self, kind: &str) -> Refusal {
        Refusal::new(
            Cause::RecordDamaged,
            format!(
                "The record of {kind} {} ({}) cannot be read: {}",
                self.name, self.id, self.why
            ),
            "Nothing is started for it. Its servers end by themselves, and anyrig ps lists them",
        )
    }
}

/// Writes it as it stands now.
pub(crate) fn put<T: Thing>(change: &Change<'_>, thing: &T) -> Result<(), Refusal> {
    let body = serde_json::to_string(thing)
        .map_err(|e| Refusal::internal(format!("A {} is no JSON: {e}", T::KIND)))?;
    let limit = thing.limit();
    let limit = limit.as_ref();
    // A limit too large for the table becomes a lower one, and never a higher one.
    let most = limit.map(|its| i64::try_from(its.most.micros()).unwrap_or(i64::MAX));
    let since = limit.and_then(|its| its.since);
    let written = change.tables().execute(
        "INSERT INTO fleets (id, kind, name, open, changed_at, body, keys, most, since)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (id) DO UPDATE SET open = excluded.open, changed_at = excluded.changed_at,
                                        body = excluded.body, keys = excluded.keys, most = excluded.most,
                                        since = excluded.since",
        params![
            thing.id().as_str(),
            T::KIND,
            thing.name(),
            thing.is_open(),
            thing.changed_at().as_millisecond(),
            body,
            limit.map(|its| its.keys.as_str()),
            most,
            since.map(Timestamp::as_millisecond),
        ],
    );
    match written {
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == ErrorCode::ConstraintViolation => {
            Err(Refusal::new(
                Cause::KeyTaken,
                format!(
                    "There is an open {} called {} already",
                    T::KIND,
                    thing.name()
                ),
                format!(
                    "Give another name, or end that one first. See it: {}",
                    T::LIST
                ),
            ))
        }
        Err(e) => Err(refused("could not keep a change", &e)),
    }
}

/// All of a kind, or only the open ones, oldest first, and the ones that cannot be read apart.
pub(crate) fn list<T: Thing>(
    store: &Store,
    only_open: bool,
) -> Result<(Vec<T>, Vec<Unread>), Refusal> {
    let read = || -> rusqlite::Result<(Vec<T>, Vec<Unread>)> {
        let mut query = store.tables().prepare(
            "SELECT id, name, body FROM fleets WHERE kind = ?1 AND (open = 1 OR ?2 = 0) ORDER BY id",
        )?;
        let rows = query.query_map(params![T::KIND, only_open], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let (mut all, mut unread) = (Vec::new(), Vec::new());
        for row in rows {
            let (id, name, body) = row?;
            match serde_json::from_str(&body) {
                Ok(thing) => all.push(thing),
                Err(e) => unread.push(Unread {
                    id,
                    name,
                    why: e.to_string(),
                }),
            }
        }
        Ok((all, unread))
    };
    read().map_err(|e| refused("could not be read", &e))
}

/// The one with this ID, as this change sees it.
pub(crate) fn get_in<T: Thing>(change: &Change<'_>, id: &RecordId) -> Result<T, Refusal> {
    let body: String = change
        .tables()
        .query_row(
            "SELECT body FROM fleets WHERE id = ?1 AND kind = ?2",
            params![id.as_str(), T::KIND],
            |row| row.get(0),
        )
        .map_err(|e| refused("could not be read", &e))?;
    serde_json::from_str(&body).map_err(|e| {
        let unread = Unread {
            id: id.to_string(),
            name: String::new(),
            why: e.to_string(),
        };
        unread.refusal(T::KIND)
    })
}

/// The one with this ID, as it stands now.
pub(crate) fn get<T: Thing>(store: &Store, id: &RecordId) -> Result<T, Refusal> {
    let (all, unread) = list::<T>(store, false)?;
    if let Some(found) = all.into_iter().find(|one| one.id() == id) {
        return Ok(found);
    }
    let unread = unread.iter().find(|one| one.id == id.as_str());
    Err(unread.map_or_else(|| none::<T>(id.as_str()), |one| one.refusal(T::KIND)))
}

/// The one that this name or ID means: an open one, or else the newest past one.
pub(crate) fn find<T: Thing>(store: &Store, word: &str) -> Result<T, Refusal> {
    let (all, unread) = list::<T>(store, false)?;
    let is_it = |one: &T| one.name() == word || one.id().as_str() == word;
    let mut found: Vec<T> = all.into_iter().filter(is_it).collect();
    if let Some(at) = found.iter().position(Thing::is_open) {
        return Ok(found.swap_remove(at));
    }
    // A past one never stands in for one that nobody can read and that may still be open.
    if let Some(one) = unread.iter().find(|one| one.name == word || one.id == word) {
        return Err(one.refusal(T::KIND));
    }
    found.pop().ok_or_else(|| none::<T>(word))
}

fn none<T: Thing>(word: &str) -> Refusal {
    Refusal::new(
        Cause::NotFound,
        format!("There is no {} called {word}", T::KIND),
        format!("See all of them: {}", T::LIST),
    )
}

/// The IDs of everything that is open, of whatever kind, also of what cannot be read.
pub(crate) fn ids(store: &Store) -> Result<Vec<String>, Refusal> {
    let read = || -> rusqlite::Result<Vec<String>> {
        let mut query = store
            .tables()
            .prepare("SELECT id FROM fleets WHERE open = 1 ORDER BY id")?;
        query.query_map([], |row| row.get(0))?.collect()
    };
    read().map_err(|e| refused("could not be read", &e))
}
