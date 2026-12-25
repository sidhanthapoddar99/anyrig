//! Prices at a moment, as rows.

use anyrig_types::{cause::Refusal, money::Usd, server::Capacity};
use jiff::Timestamp;
use rusqlite::{Row as Its, params};

use super::{dollars, number, rows, there, time, word};
use crate::{Change, Store};

/// Which price it is: of one type, or of one model and count of GPUs on a market.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Series {
    pub provider: String,
    pub region: String,
    pub what: String,
    pub is_spot: bool,
}

impl Series {
    fn capacity(&self) -> &'static str {
        word(if self.is_spot {
            Capacity::Spot
        } else {
            Capacity::OnDemand
        })
    }
}

/// Who saw a price.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The provider told it as its past.
    Provider,
    /// anyrig saw it in a list.
    Seen,
}

impl Source {
    const fn word(self) -> &'static str {
        match self {
            Self::Provider => "provider",
            Self::Seen => "seen",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointRow {
    pub at: Timestamp,
    pub lowest: Usd,
    pub highest: Usd,
    /// How many offers of a market stood behind it. Nothing for a price list.
    pub offers: Option<u32>,
}

fn read(row: &Its<'_>) -> rusqlite::Result<PointRow> {
    Ok(PointRow {
        at: there(time(row, 0)?, 0)?,
        lowest: there(dollars(row, 1)?, 1)?,
        highest: there(dollars(row, 2)?, 2)?,
        offers: row.get(3)?,
    })
}

impl Change<'_> {
    /// The newest point, as this change sees it.
    pub fn last_point(&self, of: &Series, from: Source) -> Result<Option<PointRow>, Refusal> {
        let all = rows(
            &self.transaction,
            "SELECT at, lowest_micros, highest_micros, offers FROM price_points
             WHERE provider = ?1 AND region = ?2 AND what = ?3 AND capacity = ?4 AND source = ?5
             ORDER BY at DESC LIMIT 1",
            params![of.provider, of.region, of.what, of.capacity(), from.word()],
            read,
        )?;
        Ok(all.into_iter().next())
    }

    /// Writes a point, in the place of the one at the same moment.
    pub fn put_point(&self, of: &Series, from: Source, point: &PointRow) -> Result<(), Refusal> {
        self.catalog(
            "INSERT OR REPLACE INTO price_points
                 (provider, region, what, capacity, source, at, lowest_micros, highest_micros, offers)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                of.provider,
                of.region,
                of.what,
                of.capacity(),
                from.word(),
                point.at.as_millisecond(),
                number(point.lowest.micros()),
                number(point.highest.micros()),
                point.offers,
            ],
        )?;
        Ok(())
    }

    /// Deletes the points of a provider that are older than `before`. The last one before that moment stays,
    /// because it says what the price was then.
    pub fn forget_points(&self, provider: &str, before: Timestamp) -> Result<(), Refusal> {
        self.catalog(
            "DELETE FROM price_points AS old WHERE provider = ?1 AND at < ?2 AND EXISTS (
                 SELECT 1 FROM price_points AS newer
                 WHERE newer.provider = old.provider AND newer.region = old.region AND newer.what = old.what
                   AND newer.capacity = old.capacity AND newer.source = old.source
                   AND newer.at > old.at AND newer.at <= ?2)",
            params![provider, before.as_millisecond()],
        )?;
        Ok(())
    }

    /// Writes down that the provider was asked for the past of this.
    pub fn asked_for_past(&self, of: &Series, at: Timestamp) -> Result<(), Refusal> {
        self.catalog(
            "INSERT INTO price_questions (provider, region, what, asked_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO UPDATE SET asked_at = excluded.asked_at",
            params![of.provider, of.region, of.what, at.as_millisecond()],
        )?;
        Ok(())
    }
}

impl Store {
    /// Every point of this price from one source, oldest first.
    pub fn points(&self, of: &Series, from: Source) -> Result<Vec<PointRow>, Refusal> {
        rows(
            &self.connection,
            "SELECT at, lowest_micros, highest_micros, offers FROM price_points
             WHERE provider = ?1 AND region = ?2 AND what = ?3 AND capacity = ?4 AND source = ?5 ORDER BY at",
            params![of.provider, of.region, of.what, of.capacity(), from.word()],
            read,
        )
    }

    /// When the provider was last asked for the past of this.
    pub fn past_asked_at(&self, of: &Series) -> Result<Option<Timestamp>, Refusal> {
        let all = rows(
            &self.connection,
            "SELECT asked_at FROM price_questions WHERE provider = ?1 AND region = ?2 AND what = ?3",
            params![of.provider, of.region, of.what],
            |row| time(row, 0),
        )?;
        Ok(all.into_iter().flatten().next())
    }

    /// Everything that a price of this provider is kept for, by region and name.
    pub fn series(&self, provider: &str) -> Result<Vec<Series>, Refusal> {
        rows(
            &self.connection,
            "SELECT DISTINCT region, what, capacity FROM price_points WHERE provider = ?1
             ORDER BY region, what, capacity",
            [provider],
            |row| {
                let capacity: String = row.get(2)?;
                Ok(Series {
                    provider: provider.to_owned(),
                    region: row.get(0)?,
                    what: row.get(1)?,
                    is_spot: capacity == word(Capacity::Spot),
                })
            },
        )
    }
}
