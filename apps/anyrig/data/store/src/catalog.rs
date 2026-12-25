//! What the providers said of their types and regions, as rows. Nothing here decides anything.

mod points;

use std::collections::BTreeMap;

use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    server::Capacity,
    specs::{Arch, Gpus, Specs},
    units::OwnPrice,
};
use jiff::Timestamp;
use rusqlite::{Connection, Row as Its, params};

pub use points::{PointRow, Series, Source};

use crate::{Change, Store, failed};

/// Whose list it is: a login of a provider, and the word that the region was asked with.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ListKey {
    pub provider: String,
    pub profile: String,
    pub region: String,
}

/// How the last question for a list went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRow {
    pub key: ListKey,
    pub asked_at: Timestamp,
    /// When the provider said the oldest part of it. Nothing before the first answer.
    pub as_of: Option<Timestamp>,
    /// Why the last question got no answer. What was there before stays.
    pub problem: Option<Refusal>,
}

/// One type in a list. What the provider did not say is `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferRow {
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    pub price: Usd,
    pub now: Option<Usd>,
    pub specs: Specs,
    pub traffic_out: Option<Usd>,
    pub least: Option<Usd>,
    pub after_end: Option<Usd>,
    pub until: Option<Timestamp>,
    pub host: Option<String>,
    /// The price of an hour in the unit that the account really pays with, in the provider's own words.
    pub own_price: Option<OwnPrice>,
    /// How many servers can come of it, where it is one certain machine.
    pub most_servers: Option<u32>,
    pub as_of: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionRow {
    pub name: String,
    pub place: Option<String>,
    pub country: Option<String>,
    /// Thousandths of a degree north and east.
    pub at: Option<(i32, i32)>,
    pub is_on: Option<bool>,
    pub as_of: Timestamp,
}

pub(crate) const fn word(capacity: Capacity) -> &'static str {
    match capacity {
        Capacity::OnDemand => "on-demand",
        Capacity::Spot => "spot",
    }
}

/// A number that SQLite cannot hold becomes the largest one, so a price is never too low.
pub(crate) fn number(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) fn dollars(row: &Its<'_>, at: usize) -> rusqlite::Result<Option<Usd>> {
    let micros: Option<i64> = row.get(at)?;
    Ok(micros
        .and_then(|its| u64::try_from(its).ok())
        .map(Usd::from_micros))
}

pub(crate) fn time(row: &Its<'_>, at: usize) -> rusqlite::Result<Option<Timestamp>> {
    let ms: Option<i64> = row.get(at)?;
    Ok(ms.and_then(|its| Timestamp::from_millisecond(its).ok()))
}

/// A column that is never empty. One that holds nothing readable is an error, and never a guess.
pub(crate) fn there<T>(value: Option<T>, at: usize) -> rusqlite::Result<T> {
    value.ok_or(rusqlite::Error::InvalidColumnIndex(at))
}

/// A price in units that cannot be read is an error, because without it the dollars beside it look like the real price.
fn own_price(row: &Its<'_>, at: usize) -> rusqlite::Result<Option<OwnPrice>> {
    let text: Option<String> = row.get(at)?;
    text.map(|text| there(serde_json::from_str(&text).ok(), at))
        .transpose()
}

fn rows<T>(
    connection: &Connection,
    sql: &str,
    with: impl rusqlite::Params,
    read: impl FnMut(&Its<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, Refusal> {
    let run = || {
        let mut statement = connection.prepare_cached(sql)?;
        statement
            .query_map(with, read)?
            .collect::<rusqlite::Result<Vec<_>>>()
    };
    run().map_err(|e: rusqlite::Error| failed("could not read the kept lists", &e))
}

impl Change<'_> {
    fn catalog(&self, sql: &str, with: impl rusqlite::Params) -> Result<usize, Refusal> {
        let run = || self.transaction.prepare_cached(sql)?.execute(with);
        run().map_err(|e| failed("could not keep a list", &e))
    }

    /// Puts this answer in the place of the whole list before it. An empty one does that too, because a market
    /// can be empty.
    pub fn put_list(
        &self,
        key: &ListKey,
        asked_at: Timestamp,
        offers: &[OfferRow],
    ) -> Result<(), Refusal> {
        let (provider, profile, list) = (&key.provider, &key.profile, &key.region);
        // An empty answer is as old as the question.
        let as_of = offers.iter().map(|one| one.as_of).min().unwrap_or(asked_at);
        self.catalog(
            "DELETE FROM catalog_offers WHERE provider = ?1 AND profile = ?2 AND list = ?3",
            params![provider, profile, list],
        )?;
        self.catalog(
            "INSERT INTO catalog_lists (provider, profile, region, asked_at, as_of, problem)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)
             ON CONFLICT DO UPDATE SET asked_at = excluded.asked_at, as_of = excluded.as_of, problem = NULL",
            params![provider, profile, list, asked_at.as_millisecond(), as_of.as_millisecond()],
        )?;
        for one in offers {
            let gpus = one.specs.gpus.as_ref();
            let own_price = one
                .own_price
                .as_ref()
                .map(serde_json::to_string)
                .transpose();
            let own_price =
                own_price.map_err(|e| Refusal::internal(format!("A price is no JSON: {e}")))?;
            // The first of two with one name stays, because a start takes the first one too.
            self.catalog(
                "INSERT INTO catalog_offers (provider, profile, list, region, server_type, capacity, price_micros,
                     now_micros, cpus, memory_mib, gpu_count, gpu_model, gpu_memory_mib, arch, traffic_out_micros,
                     least_micros, after_end_micros, until, host, as_of, own_price, most_servers)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20,
                     ?21, ?22)
                 ON CONFLICT DO NOTHING",
                params![
                    provider,
                    profile,
                    list,
                    one.region,
                    one.server_type,
                    word(one.capacity),
                    number(one.price.micros()),
                    one.now.map(|its| number(its.micros())),
                    one.specs.cpus,
                    one.specs.memory_mib.map(number),
                    gpus.map(|its| its.count),
                    gpus.and_then(|its| its.model.as_ref()),
                    gpus.and_then(|its| its.memory_mib).map(number),
                    one.specs.arch.map(Arch::word),
                    one.traffic_out.map(|its| number(its.micros())),
                    one.least.map(|its| number(its.micros())),
                    one.after_end.map(|its| number(its.micros())),
                    one.until.map(Timestamp::as_millisecond),
                    one.host,
                    one.as_of.as_millisecond(),
                    own_price,
                    one.most_servers,
                ],
            )?;
        }
        Ok(())
    }

    /// Writes down that a question got no answer. The list before it stays, with its age.
    pub fn put_list_problem(
        &self,
        key: &ListKey,
        asked_at: Timestamp,
        why: &Refusal,
    ) -> Result<(), Refusal> {
        let why = serde_json::to_string(why)
            .map_err(|e| Refusal::internal(format!("A refusal is no JSON: {e}")))?;
        self.catalog(
            "INSERT INTO catalog_lists (provider, profile, region, asked_at, problem) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT DO UPDATE SET asked_at = excluded.asked_at, problem = excluded.problem",
            params![key.provider, key.profile, key.region, asked_at.as_millisecond(), why],
        )?;
        Ok(())
    }

    /// Deletes the lists and the regions that nobody asked for since `before`, and the oldest lists beyond the
    /// `most` newest ones. One of an account that left the config goes this way too.
    pub fn forget_lists(&self, before: Timestamp, most: u32) -> Result<(), Refusal> {
        self.catalog(
            "DELETE FROM catalog_lists WHERE asked_at < ?1 OR (provider, profile, region) NOT IN (
                 SELECT provider, profile, region FROM catalog_lists
                 ORDER BY asked_at DESC, provider, profile, region LIMIT ?2)",
            params![before.as_millisecond(), most],
        )?;
        self.catalog(
            "DELETE FROM catalog_offers WHERE (provider, profile, list) NOT IN (
                 SELECT provider, profile, region FROM catalog_lists)",
            [],
        )?;
        self.catalog(
            "DELETE FROM catalog_regions WHERE as_of < ?1",
            [before.as_millisecond()],
        )?;
        Ok(())
    }

    /// Puts these regions in the place of all that this login had.
    pub fn put_regions(
        &self,
        provider: &str,
        profile: &str,
        regions: &[RegionRow],
    ) -> Result<(), Refusal> {
        self.catalog(
            "DELETE FROM catalog_regions WHERE provider = ?1 AND profile = ?2",
            params![provider, profile],
        )?;
        for one in regions {
            self.catalog(
                "INSERT OR REPLACE INTO catalog_regions
                     (provider, profile, name, place, country, north, east, is_on, as_of)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    provider,
                    profile,
                    one.name,
                    one.place,
                    one.country,
                    one.at.map(|(north, _)| north),
                    one.at.map(|(_, east)| east),
                    one.is_on,
                    one.as_of.as_millisecond(),
                ],
            )?;
        }
        Ok(())
    }

    /// Keeps why this server runs where it does.
    pub fn put_choice(
        &self,
        server: &RecordId,
        reason: &str,
        at: Timestamp,
    ) -> Result<(), Refusal> {
        self.catalog(
            "INSERT INTO catalog_choices (server, reason, at) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            params![server.as_str(), reason, at.as_millisecond()],
        )?;
        Ok(())
    }
}

impl Store {
    /// How the last question for each kept list went.
    pub fn lists(&self) -> Result<Vec<ListRow>, Refusal> {
        let read = |row: &Its<'_>| {
            let problem: Option<String> = row.get(5)?;
            let problem = problem.map(|text| {
                serde_json::from_str(&text)
                    .unwrap_or_else(|_| Refusal::internal("The last question got no answer"))
            });
            Ok(ListRow {
                key: ListKey {
                    provider: row.get(0)?,
                    profile: row.get(1)?,
                    region: row.get(2)?,
                },
                asked_at: there(time(row, 3)?, 3)?,
                as_of: time(row, 4)?,
                problem,
            })
        };
        let sql = "SELECT provider, profile, region, asked_at, as_of, problem FROM catalog_lists";
        rows(&self.connection, sql, [], read)
    }

    /// Every type of this list.
    pub fn list_offers(&self, key: &ListKey) -> Result<Vec<OfferRow>, Refusal> {
        let read = |row: &Its<'_>| {
            let capacity: String = row.get(2)?;
            let arch: Option<String> = row.get(10)?;
            let count: Option<u32> = row.get(7)?;
            let memory = |at| -> rusqlite::Result<Option<u64>> {
                let mib: Option<i64> = row.get(at)?;
                Ok(mib.and_then(|mib| u64::try_from(mib).ok()))
            };
            let (model, each) = (row.get(8)?, memory(9)?);
            Ok(OfferRow {
                region: row.get(0)?,
                server_type: row.get(1)?,
                capacity: if capacity == word(Capacity::Spot) {
                    Capacity::Spot
                } else {
                    Capacity::OnDemand
                },
                price: there(dollars(row, 3)?, 3)?,
                now: dollars(row, 4)?,
                specs: Specs {
                    cpus: row.get(5)?,
                    memory_mib: memory(6)?,
                    gpus: count.map(|count| Gpus {
                        count,
                        model,
                        memory_mib: each,
                    }),
                    arch: arch.as_deref().and_then(Arch::named),
                },
                traffic_out: dollars(row, 11)?,
                least: dollars(row, 12)?,
                after_end: dollars(row, 13)?,
                until: time(row, 14)?,
                host: row.get(15)?,
                as_of: there(time(row, 16)?, 16)?,
                own_price: own_price(row, 17)?,
                most_servers: row.get(18)?,
            })
        };
        rows(
            &self.connection,
            "SELECT region, server_type, capacity, price_micros, now_micros, cpus, memory_mib, gpu_count, gpu_model,
                    gpu_memory_mib, arch, traffic_out_micros, least_micros, after_end_micros, until, host, as_of,
                    own_price, most_servers
             FROM catalog_offers WHERE provider = ?1 AND profile = ?2 AND list = ?3",
            params![key.provider, key.profile, key.region],
            read,
        )
    }

    /// The logins whose regions are kept, as provider and profile.
    pub fn region_logins(&self) -> Result<Vec<(String, String)>, Refusal> {
        let sql =
            "SELECT DISTINCT provider, profile FROM catalog_regions ORDER BY provider, profile";
        rows(&self.connection, sql, [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
    }

    /// The regions of this login, by name.
    pub fn regions(&self, provider: &str, profile: &str) -> Result<Vec<RegionRow>, Refusal> {
        let read = |row: &Its<'_>| {
            let (north, east): (Option<i32>, Option<i32>) = (row.get(3)?, row.get(4)?);
            Ok(RegionRow {
                name: row.get(0)?,
                place: row.get(1)?,
                country: row.get(2)?,
                at: north.zip(east),
                is_on: row.get(5)?,
                as_of: there(time(row, 6)?, 6)?,
            })
        };
        rows(
            &self.connection,
            "SELECT name, place, country, north, east, is_on, as_of FROM catalog_regions
             WHERE provider = ?1 AND profile = ?2 ORDER BY name",
            params![provider, profile],
            read,
        )
    }

    /// Why anyrig chose the place of this server, when it did.
    pub fn choice(&self, server: &RecordId) -> Result<Option<String>, Refusal> {
        let sql = "SELECT reason FROM catalog_choices WHERE server = ?1";
        let all = rows(&self.connection, sql, [server.as_str()], |row| row.get(0))?;
        Ok(all.into_iter().next())
    }

    /// The same for every server that has one.
    pub fn choices(&self) -> Result<BTreeMap<RecordId, String>, Refusal> {
        let sql = "SELECT server, reason FROM catalog_choices";
        let all: Vec<(String, String)> = rows(&self.connection, sql, [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        // One whose ID cannot be read belongs to no server that is shown.
        let known = all
            .into_iter()
            .filter_map(|(id, why)| Some((id.parse().ok()?, why)));
        Ok(known.collect())
    }
}
