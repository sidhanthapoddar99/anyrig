//! What providers said about money, and the credits that a person typed in. Every answer stays as it was,
//! and the newest one counts.
//!
//! An amount or a word that cannot be read back is an error, because a line that is left out would look like a
//! cheaper month.

mod balances;
mod bills;
mod entered;

use rusqlite::{Row, types::Type};

pub use balances::{KeptBalance, KeptBalances};
pub use bills::{KeptBill, KeptLine, KeptQuestion, KeptTags};
pub use entered::EnteredCredit;

/// The word in the `unit` columns for an amount in dollars.
pub const USD: &str = "usd";

/// One login at a provider, and the account that it opened when it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Of<'a> {
    pub provider: &'a str,
    pub profile: &'a str,
    pub account_id: &'a str,
}

/// An amount as it is kept: dollars in millionths, and every other unit in thousandths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptAmount {
    Micros(u64),
    Thousandths(u64),
}

impl KeptAmount {
    /// The two columns, of which exactly one is filled.
    fn columns(&self) -> Result<(Option<i64>, Option<i64>), rusqlite::Error> {
        Ok(match self {
            Self::Micros(micros) => (Some(small(*micros)?), None),
            Self::Thousandths(thousandths) => (None, Some(small(*thousandths)?)),
        })
    }

    fn of(row: &Row<'_>, micros: &str, thousandths: &str) -> rusqlite::Result<Option<Self>> {
        let (as_micros, as_thousandths) = (whole(row, micros)?, whole(row, thousandths)?);
        Ok(as_micros
            .map(Self::Micros)
            .or(as_thousandths.map(Self::Thousandths)))
    }
}

/// SQLite counts to 2^63. An amount above that is refused and never cut.
fn small(number: u64) -> rusqlite::Result<i64> {
    i64::try_from(number).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

/// A number that is never negative.
fn whole(row: &Row<'_>, column: &str) -> rusqlite::Result<Option<u64>> {
    let number: Option<i64> = row.get(column)?;
    number
        .map(|number| u64::try_from(number).map_err(|e| unread(Type::Integer, e)))
        .transpose()
}

fn unread(kind: Type, error: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, kind, Box::new(error))
}

/// A moment in milliseconds since 1970.
fn moment(millis: i64) -> rusqlite::Result<jiff::Timestamp> {
    jiff::Timestamp::from_millisecond(millis).map_err(|e| unread(Type::Integer, e))
}

/// A text that has a form of its own, such as a day or an ID.
fn parsed<T: std::str::FromStr>(text: &str) -> rusqlite::Result<T>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    text.parse().map_err(|e| unread(Type::Text, e))
}
