//! Giving a server that waits to whoever asks for one.
//!
//! Nothing is started and no money is set aside: the server counts under the person's caps since its own start.
//! Its end stays where it was proved. Only what it is called, and whose it is, changes.

use std::collections::BTreeMap;

use anyrig_store::Change;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::ServerState,
};

use crate::{Lifecycle, not_a_server, server_mut};

/// What the server is called from now on.
#[derive(Clone, Debug, Default)]
pub struct HandOver {
    pub name: String,
    pub description: String,
    pub project: Option<String>,
    pub labels: BTreeMap<String, String>,
}

impl Lifecycle<'_> {
    /// Gives this server its new name, project and labels, all in one change of the database. `also` runs inside
    /// that change and says whether nobody else has taken the server. The request key stays, because it says
    /// under which limit the server was started.
    pub async fn hand_over(
        &self,
        id: &RecordId,
        to: &HandOver,
        also: impl FnOnce(&Change<'_>) -> Result<(), Refusal>,
    ) -> Result<Record, Refusal> {
        let _lock = self.lock(id.as_str()).await?;
        let now = self.clock.now();
        self.store.write(|write| {
            let records = write.list(false)?;
            let found = records.sound.iter().find(|record| record.id == *id);
            let mut record = found.cloned().ok_or_else(|| not_a_server(id))?;
            let server = server_mut(&mut record)?;
            // Whoever ends the servers that it was started with must not end this one too.
            server.group = None;
            let runs = server.state == ServerState::Proved
                && server.proved_end.is_some_and(|end| end > now);
            if !runs {
                return Err(Refusal::new(
                    Cause::NotHealthy,
                    format!("Server {id} is not running any more"),
                    "Ask again for another one",
                ));
            }
            also(write)?;
            // The proofs come from inside the change, so a start that is just at work never looks lost.
            let mut lost = self.home.proofs()?;
            lost.retain(|one| !records.know(one));
            let book = anyrig_caps::Book::open(&records, &lost, self.config, now, self.zone)?;
            book.check_for_project(&record, to.project.as_deref())?;
            record.name.clone_from(&to.name);
            record.description.clone_from(&to.description);
            record.project.clone_from(&to.project);
            record.labels.clone_from(&to.labels);
            record.changed_at = now;
            write.put(&record)?;
            Ok(record)
        })
    }
}
