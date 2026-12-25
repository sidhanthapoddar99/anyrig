//! Looking: one session by its ID, and the whole list.

use anyrig_provider_contract::{Failure, FailureKind, Machine, Seen, Thing};

use crate::{
    Colab,
    google::call::Caller,
    google::refused::{Refused, What, unreadable},
    google::runtime::{Runtime, record},
    start::notes::Started,
    units::offers::name_of,
    units::uses::Use,
};

impl Caller {
    /// `None` only when Google's API itself says that there is no such session.
    pub(crate) async fn runtime(&self, id: &str) -> Result<Option<Runtime>, Refused> {
        known(id)?;
        let call = "runtimes.get";
        let said = match self.read(call, &format!("/v1beta/runtimes/{id}")).await {
            Ok(said) => said,
            Err(refused) if refused.what == What::Missing => return Ok(None),
            Err(refused) => return Err(refused),
        };
        let runtime = Runtime::read(call, &said)?;
        if runtime.id != id {
            let why = "it is about another session than the one that was asked for";
            return Err(unreadable(call, why));
        }
        self.has_shown(&runtime);
        Ok(Some(runtime))
    }

    /// Every session of the account, also those from the browser.
    pub(crate) async fn runtimes(&self) -> Result<Vec<Runtime>, Refused> {
        let call = "runtimes.list";
        let all = self.all(call, "/v1beta/runtimes", "runtimes").await?;
        let all: Result<Vec<_>, _> = all.iter().map(|said| Runtime::read(call, said)).collect();
        let all = all?;
        all.iter().for_each(|runtime| self.has_shown(runtime));
        Ok(all)
    }
}

/// Refuses an ID that anyrig did not choose. Such a session belongs to the browser or to another program.
pub(crate) fn known(id: &str) -> Result<(), Failure> {
    record(id).map(drop).ok_or_else(|| unknown(id))
}

pub(crate) fn unknown(id: &str) -> Failure {
    let why = format!("{id:?} is no session of Google Colab that anyrig started");
    Failure::new(FailureKind::Unsupported, why)
        .with_fix("Look at it on https://colab.research.google.com")
}

impl Colab {
    /// The session as a machine. Whether its start is finished stands on this computer alone, because Colab has
    /// no tags, and a look into the session would count there as use of it.
    pub(crate) fn machine(&self, runtime: &Runtime) -> Result<Machine, Failure> {
        // It is there, so the request that made it is over.
        self.caller
            .notes
            .saw(&runtime.id, self.caller.clock.now())?;
        let unfinished = self.unfinished(runtime)?;
        Ok(Machine {
            id: runtime.id.clone(),
            tag: runtime.tag(),
            pending: unfinished.is_some(),
            // Everything of a session goes with it, also its disk.
            parts: Vec::new(),
            // Google says no time. While the start is not finished, the moment of our own request stands in for it.
            // The ID was made for that one request, so nothing else on the account can have it by chance.
            started_at: unfinished.map(|started| started.asked_at),
            price_per_hour: None,
        })
    }

    /// The start of this session, while it is not finished.
    fn unfinished(&self, runtime: &Runtime) -> Result<Option<Started>, Failure> {
        // An ID that anyrig did not choose never becomes a part of a file's name.
        match runtime.tag() {
            Some(_) => self.caller.notes.start(&runtime.id),
            None => Ok(None),
        }
    }

    pub(crate) async fn look_for(&self, id: &str) -> Result<Option<Machine>, Failure> {
        let found = self.ending.runtime(id).await?;
        found.map(|runtime| self.machine(&runtime)).transpose()
    }

    pub(crate) async fn look_for_all(&self, ids: &[String]) -> Result<Vec<Machine>, Failure> {
        let all = self.caller.runtimes().await?;
        let meant = all.iter().filter(|runtime| ids.contains(&runtime.id));
        meant.map(|runtime| self.machine(runtime)).collect()
    }

    pub(crate) async fn all_sessions(&self) -> Result<Vec<Seen>, Failure> {
        let seen = |runtime: &Runtime| {
            let name = runtime.spec.as_ref().and_then(name_of);
            let one = name.as_deref().and_then(Use::named);
            Ok(Seen {
                thing: Thing::Server,
                id: runtime.id.clone(),
                tag: runtime.tag(),
                pending: self.unfinished(runtime)?.is_some(),
                name: None,
                project: None,
                price_per_hour: one.and_then(Use::price_per_hour),
                server_type: name,
                // Google gives no word for it. What stands on its list uses units.
                state: "listed".to_owned(),
                started_at: None,
                planned_end: None,
                bytes: None,
            })
        };
        let all = self.caller.runtimes().await?;
        all.iter().map(seen).collect()
    }
}
