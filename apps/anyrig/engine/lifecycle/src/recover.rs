//! Cleaning up after a program that stopped halfway. It runs before anything new is started.

use anyrig_base::lock::Lock;
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::ServerState,
};
use jiff::SignedDuration;

use crate::{Lifecycle, not_a_server};

/// How long after its end a server may still be shutting down.
const LATE: SignedDuration = SignedDuration::from_mins(10);

/// What was done about one open server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It runs as its record says.
    Fine,
    /// Another program is at work on it.
    Busy,
    /// Its start or its end had stopped halfway. It was ended and is gone.
    Ended,
    /// It had ended by itself, and its record is closed now.
    HadEnded,
    /// It could not be settled. It is tried again on the next run.
    Unsettled(Refusal),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovered {
    /// The record's ID as it stands in the database.
    pub id: String,
    pub outcome: Outcome,
}

impl Lifecycle<'_> {
    /// Looks at every open server of this provider that this computer owns. One that cannot be settled
    /// never stops the others.
    pub async fn recover(&self) -> Result<Vec<Recovered>, Refusal> {
        let records = self.store.list(true)?;
        let mut recovered = Vec::new();
        for record in records.sound {
            if record.server().is_none()
                || record.owner != *self.node
                || record.account.provider != self.provider.name()
            {
                continue;
            }
            let outcome = self
                .settle(&record.id)
                .await
                .unwrap_or_else(Outcome::Unsettled);
            recovered.push(Recovered {
                id: record.id.to_string(),
                outcome,
            });
        }
        for damaged in records.damaged {
            let refusal = Refusal::new(
                Cause::RecordDamaged,
                format!("Record {} cannot be read: {}", damaged.id, damaged.why),
                "End its server, then try again",
            );
            recovered.push(Recovered {
                id: damaged.id,
                outcome: Outcome::Unsettled(refusal),
            });
        }
        Ok(recovered)
    }

    async fn settle(&self, id: &RecordId) -> Result<Outcome, Refusal> {
        let Some(_lock) = Lock::try_take(&self.home.lock(id.as_str()))? else {
            return Ok(Outcome::Busy);
        };
        // Read again under the lock: the program that held it may just have finished.
        let Some(Row::Sound(record)) = self.store.get(id)? else {
            return Ok(Outcome::Busy);
        };
        let mut record: Record = *record;
        let server = record.server().ok_or_else(|| not_a_server(id))?;
        match (server.state, server.provider_id.clone()) {
            (ServerState::Gone, _) => Ok(Outcome::HadEnded),
            (ServerState::Proved, Some(provider_id)) => {
                self.same_account(&record.account.account_id).await?;
                let (disks, reserved, proved) =
                    (server.disks.clone(), server.reserved_end, server.proved_end);
                if self.provider.is_gone(&provider_id, &disks).await? {
                    let gone_at = self.latest_end(&mut record)?;
                    self.close(&mut record, gone_at, None)?;
                    return Ok(Outcome::HadEnded);
                }
                if self.clock.now().duration_since(reserved) > LATE {
                    // Its own end did not work, so nothing else will ever end it.
                    return self.finish(&mut record).await.map(|()| Outcome::Ended);
                }
                if proved != Some(reserved) {
                    // An extend stopped halfway. The server knows which end it holds.
                    let end = self
                        .provider
                        .prove_end(&provider_id)
                        .await?
                        .filter(|end| *end <= reserved);
                    self.keep(&mut record, |server| {
                        server.proved_end = end.or(server.proved_end)
                    })?;
                }
                Ok(Outcome::Fine)
            }
            _ => self.finish(&mut record).await.map(|()| Outcome::Ended),
        }
    }
}
