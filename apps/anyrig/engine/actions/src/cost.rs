//! What a past server or a kept thing did cost, when anyrig's own record of that is lost: a person reads it at the
//! provider and has it written down, so that the caps can be told again.

use anyrig_base::random;
use anyrig_caps::{Book, Hidden};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::{Body, RECORD_VERSION, Record, Said, Statement},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::Engine;

/// More than this is a slip of the finger. It could never be taken back, and it would close every cap.
const MOST: Usd = Usd::from_micros(1_000_000_000_000);

/// A past server, bucket, snapshot or image whose own record does not say what it did cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Unsaid {
    /// The ID of the record that hides it.
    pub id: String,
    pub provider: String,
    /// The account's name in the config, or else the name of the login.
    pub account: String,
    /// The provider's own ID of it, to look for in its bill.
    pub provider_id: Option<String>,
    /// True for a bucket, a snapshot or an image, and false for a server.
    pub is_kept: bool,
    /// The latest moment that it can have cost something. Nothing when nobody knows.
    #[schemars(with = "Option<String>")]
    pub until: Option<Timestamp>,
    /// It did not cost less, as far as other records say.
    pub least: Usd,
    /// Why its cost cannot be read.
    pub why: String,
    /// Only a newer anyrig can read it, so an update tells the cost again and nobody has to say it.
    pub is_newer: bool,
    /// What people said, oldest first. The last one counts.
    pub said: Vec<Said>,
}

impl Unsaid {
    fn of(one: &Hidden<'_>) -> Self {
        let said = one.statement().map(|its| its.said.clone());
        Self {
            id: one.id.to_owned(),
            provider: one.account.provider.clone(),
            account: one.named.unwrap_or(&one.account.profile).to_owned(),
            provider_id: one.provider_id.map(ToOwned::to_owned),
            is_kept: one.is_kept,
            until: Some(one.until).filter(|until| *until != Timestamp::MAX),
            least: one.least.max(
                one.statement()
                    .and_then(Statement::amount)
                    .unwrap_or_default(),
            ),
            why: one.why.to_owned(),
            is_newer: one.is_newer,
            said: said.unwrap_or_default(),
        }
    }
}

impl Engine {
    /// Everything past whose cost anyrig cannot read, also when somebody said it since.
    pub fn unsaid(&self) -> Result<Vec<Unsaid>, Refusal> {
        let records = self.store.list(false)?;
        let book = Book::open(&records, &[], &self.config, self.now(), &self.zone)?;
        Ok(book.hidden.iter().map(Unsaid::of).collect())
    }

    /// The one with this ID, when this can be written down for it. It changes nothing.
    pub fn may_say(&self, id: &str, amount: Usd) -> Result<Unsaid, Refusal> {
        let records = self.store.list(false)?;
        let book = Book::open(&records, &[], &self.config, self.now(), &self.zone)?;
        self.sayable(&book, id, amount).map(Unsaid::of)
    }

    /// Writes down what a person read in the provider's own bill, with who said it and when. It is looked at
    /// again in the same change, because another program may have changed the record since.
    pub fn say(&self, id: &str, amount: Usd, by: &str) -> Result<Unsaid, Refusal> {
        self.store.write(|write| {
            let records = write.list(false)?;
            let now = self.now();
            let book = Book::open(&records, &[], &self.config, now, &self.zone)?;
            let one = self.sayable(&book, id, amount)?;
            let mut record = match one.said {
                Some(record) => record.clone(),
                None => Record {
                    version: RECORD_VERSION,
                    id: random::record_id(now)?,
                    owner: self.node.clone(),
                    requester: self.node.clone(),
                    name: "cost".to_owned(),
                    description: String::new(),
                    project: None,
                    account: one.account.clone(),
                    labels: std::collections::BTreeMap::new(),
                    created_at: now,
                    changed_at: now,
                    body: Body::Statement(Statement {
                        of: id.to_owned(),
                        // It is over by now, whatever a damaged row says.
                        until: one.until.min(now),
                        said: Vec::new(),
                    }),
                },
            };
            record.changed_at = now;
            if let Body::Statement(statement) = &mut record.body {
                statement.said.push(Said {
                    amount,
                    by: by.to_owned(),
                    at: now,
                });
            }
            write.put(&record)?;
            let mut said = Unsaid::of(one);
            if let Body::Statement(statement) = record.body {
                said.said = statement.said;
                said.least = amount;
            }
            Ok(said)
        })
    }

    fn sayable<'b, 'a>(
        &self,
        book: &'b Book<'a>,
        id: &str,
        amount: Usd,
    ) -> Result<&'b Hidden<'a>, Refusal> {
        let refused = |message: String, fix: &str| Refusal::new(Cause::Usage, message, fix);
        let Some(one) = book.hidden.iter().find(|one| one.id == id) else {
            return Err(self.not_hidden(book, id)?);
        };
        // Its proof goes only once the provider has said that it is gone.
        let is_there = |its: RecordId| its.as_str() == id;
        if self.home.proofs()?.into_iter().any(is_there) {
            return Err(still_open(id));
        }
        if self.home.kept_proofs()?.into_iter().any(is_there) {
            return Err(still_kept(id));
        }
        if one.is_newer {
            return Err(refused(
                format!("Record {id} was written by a newer anyrig, so its cost is not lost"),
                "Update anyrig, and it can be read again: anyrig update",
            ));
        }
        let its = Unsaid::of(one);
        if amount < its.least {
            let who = match its.said.last() {
                Some(said) => format!("{} said {}", said.by, said.amount),
                None => format!("the other records say {}", its.least),
            };
            let what = if one.is_kept { "Record" } else { "Server" };
            return Err(refused(
                format!(
                    "{what} {id} did cost {} at least: {who}. A known cost is never lowered",
                    its.least
                ),
                "Give that amount or a higher one",
            ));
        }
        if amount > MOST {
            let what = if one.is_kept {
                "bucket, snapshot or image"
            } else {
                "server"
            };
            return Err(refused(
                format!(
                    "{amount} is more than any {what} costs, and it could never be lowered again"
                ),
                "Give the amount in US dollars, such as 1.25",
            ));
        }
        Ok(one)
    }

    /// Why nothing can be said about it.
    fn not_hidden(&self, book: &Book<'_>, id: &str) -> Result<Refusal, Refusal> {
        if let Some(server) = book.servers.iter().find(|one| one.record.id.as_str() == id) {
            if server.record.is_open() {
                return Ok(still_open(id));
            }
            let cost = server.cost.map(|cost| cost.amount).unwrap_or_default();
            return Ok(Refusal::new(
                Cause::Usage,
                format!("What server {id} did cost is known: {cost}"),
                "Nothing has to be written down for it",
            ));
        }
        if let Some(kept) = book.kept.iter().find(|one| one.id().as_str() == id) {
            if kept.record.is_open() {
                return Ok(still_kept(id));
            }
            return Ok(Refusal::new(
                Cause::Usage,
                format!(
                    "What {} {id} did cost is known: {}",
                    kept.kept.what.word(),
                    kept.cost
                ),
                "Nothing has to be written down for it",
            ));
        }
        if self.still_open()?.iter().any(|one| one.id == id) {
            return Ok(still_open(id));
        }
        if self.still_kept()?.iter().any(|one| one == id) {
            return Ok(still_kept(id));
        }
        Ok(Refusal::new(
            Cause::NotFound,
            format!("There is nothing past with the ID {id} whose cost is not known"),
            "See each one with its ID: anyrig cost --not-known",
        ))
    }
}

fn still_open(id: &str) -> Refusal {
    Refusal::new(
        Cause::ServersRunning,
        format!("Server {id} may still cost money, so nobody can say yet what it did cost"),
        format!("End it first: anyrig down {id}"),
    )
}

fn still_kept(id: &str) -> Refusal {
    Refusal::new(
        Cause::ThingsKept,
        format!("{id} is still kept and may cost money, so nobody can say yet what it did cost"),
        format!("Delete it first: anyrig snapshot rm {id}, which takes any of these IDs"),
    )
}
