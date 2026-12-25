//! The end of a machine that no ssh reaches: a small program on it, which asks the provider for the end from inside.
//! It is set, read back and moved over the link. The machine's half is `end.py`.
//!
//! What counts as a proof is what the machine shows about the program that runs, and that this program says by
//! itself which end it goes by. What was written into a file proves nothing alone.

use std::{sync::Arc, time::Duration};

use anyrig_base::{clock::Clock, home::Home};
use anyrig_provider_contract::{
    Failure, FailureKind, Provider,
    link::{Identity, Link, Mark},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};
use jiff::{SignedDuration, Timestamp};
use tokio::time::timeout;

use super::{
    Over,
    call::refused,
    contact::{Also, Contact, Whose, look},
};
use crate::{Access, Limits, Way, end::not_proved};

/// How far the machine's clock may be from this one. Its end is late by as much.
const OFF: SignedDuration = SignedDuration::from_mins(1);
/// The program looks at its file every ten seconds.
const TAKES: Duration = Duration::from_secs(20);
/// How long an end waits for the mark. A machine that gives no answer still bills, so it is ended without.
const PATIENCE: Duration = Duration::from_secs(45);

impl Access {
    /// The way to the server with this ID. Here and nowhere else the provider is asked which one it is. A machine
    /// without ssh has to show the mark of this record, or it is not used.
    ///
    /// When the program that ends it is gone, it is started again and has to prove itself again.
    pub async fn way_to(
        home: &Home,
        server: &RecordId,
        limits: Limits,
        clock: &dyn Clock,
        (provider, provider_id): (&dyn Provider, &str),
    ) -> Result<Self, Refusal> {
        let mut access = Self::new(home, server, limits);
        if provider.identity() == Identity::HostKey {
            return Ok(access);
        }
        let link = linked(provider, server, provider_id).await?;
        let inside = inside(provider)?;
        let also = Also {
            starts: true,
            tests: true,
            wait: TAKES,
            ..Also::default()
        };
        let from = clock.now();
        let contact = look(&link, (server, inside), None, also).await?;
        contact.whose.check(server)?;
        access.found = Some(Found {
            end: end_of(&contact, from, clock.now()),
            was_gone: contact.was_running == Some(false),
        });
        access.way = Way::Link(Arc::new(Over {
            server: server.clone(),
            link,
            folder: contact.folder,
            inside,
        }));
        Ok(access)
    }

    /// The first contact with a machine that was just started. Before anything else it gets the mark of its record
    /// and its end. One that has the mark of another record already is refused and left as it is.
    pub async fn settle_in(
        home: &Home,
        limits: Limits,
        (provider, provider_id): (&dyn Provider, &str),
        mark: &Mark,
    ) -> Result<Self, Refusal> {
        let server = &mark.server;
        let link = linked(provider, server, provider_id).await?;
        let inside = inside(provider)?;
        let also = Also {
            mark: Some(mark),
            end: Some(mark.planned_end),
            starts: true,
            ..Also::default()
        };
        let contact = look(&link, (server, inside), None, also).await?;
        contact.whose.check(server)?;
        let mut access = Self::new(home, server, limits);
        access.way = Way::Link(Arc::new(Over {
            server: server.clone(),
            link,
            folder: contact.folder,
            inside,
        }));
        Ok(access)
    }

    /// Writes the mark of its record on a machine that has it already, as it is from now on.
    pub async fn mark(&self, mark: &Mark) -> Result<(), Refusal> {
        match &self.way {
            Way::Link(over) => over.mark(mark).await,
            Way::Rented | Way::Own(_) => Ok(()),
        }
    }

    /// Whether the machine with this ID says that it belongs to another record. Then it is not ended. One without a
    /// mark, or without an answer, is: its ID was made from this record, and a machine that hangs still bills.
    pub async fn is_anothers(
        server: &RecordId,
        (provider, provider_id): (&dyn Provider, &str),
    ) -> Result<bool, Refusal> {
        if provider.identity() == Identity::HostKey {
            return Ok(false);
        }
        let inside = inside(provider)?;
        let whose = async {
            let link = linked(provider, server, provider_id).await?;
            look(&link, (server, inside), None, Also::default()).await
        };
        let contact = timeout(PATIENCE, whose).await;
        Ok(matches!(
            contact,
            Ok(Ok(Contact {
                whose: Whose::Anothers,
                ..
            }))
        ))
    }
}

/// What a machine showed about its end when the way to it opened.
#[derive(Clone, Debug)]
pub(crate) struct Found {
    /// The end that it proved, or why it proved none.
    pub(crate) end: Result<Timestamp, String>,
    /// Whether the program that ends it was gone, and was started again.
    pub(crate) was_gone: bool,
}

impl Over {
    /// When the machine ends itself. The program for it has to run as it was sent, to go by that moment, and to be
    /// able to end the machine, and the clock has to be right. Anything else is a refusal that says what is wrong.
    pub(crate) async fn own_end(&self, clock: &dyn Clock) -> Result<Timestamp, Refusal> {
        let also = Also {
            tests: true,
            wait: TAKES,
            ..Also::default()
        };
        let from = clock.now();
        let contact = self.look(also).await?;
        let to = clock.now();
        contact.whose.check(&self.server)?;
        end_of(&contact, from, to).map_err(not_proved)
    }

    /// Gives the machine another end. Whether it was taken is for [`Over::own_end`] to say.
    pub(crate) async fn move_end(&self, end: Timestamp) -> Result<(), Refusal> {
        let also = Also {
            end: Some(end),
            starts: true,
            wait: TAKES,
            ..Also::default()
        };
        self.look(also).await?.whose.check(&self.server)
    }

    /// Writes the mark once more, without the word that its start is not finished.
    pub(crate) async fn mark(&self, mark: &Mark) -> Result<(), Refusal> {
        let also = Also {
            mark: Some(mark),
            ..Also::default()
        };
        let contact = self.look(also).await?;
        match &contact.whose {
            Whose::Ours(now) if now == mark => Ok(()),
            _ => Err(not_proved("it did not keep the mark of its record")),
        }
    }

    async fn look(&self, also: Also<'_>) -> Result<Contact, Refusal> {
        let whom = (&self.server, self.inside);
        look(&self.link, whom, Some(&self.folder), also).await
    }
}

fn end_of(contact: &Contact, from: Timestamp, to: Timestamp) -> Result<Timestamp, String> {
    contact.runs.clone()?;
    if contact.clock < from - OFF || contact.clock > to + OFF {
        return Err(format!(
            "its clock says {}, and here it is {to}",
            contact.clock
        ));
    }
    match contact.test {
        Some(0) => {}
        Some(_) => return Err("it cannot be ended from inside".to_owned()),
        None => return Err("it does not say whether it can be ended from inside".to_owned()),
    }
    let Some(end) = contact.end else {
        return Err("the file with its end is missing or damaged".to_owned());
    };
    if contact.seen != Some(end) {
        return Err("the program that ends it does not go by the end in its file yet".to_owned());
    }
    Timestamp::from_second(end).map_err(|e| e.to_string())
}

/// The provider's link to the machine with exactly this ID.
async fn linked(
    provider: &dyn Provider,
    server: &RecordId,
    provider_id: &str,
) -> Result<Arc<dyn Link>, Refusal> {
    let link = provider.link(provider_id).await;
    match link.map_err(|failure| refused(server, failure))? {
        Some(link) => Ok(Arc::from(link)),
        None => {
            let why = "its provider names no way to it yet";
            Err(refused(server, Failure::new(FailureKind::Unreachable, why)))
        }
    }
}

fn inside(provider: &dyn Provider) -> Result<anyrig_provider_contract::Inside, Refusal> {
    let none = || Refusal::from(provider.cannot("end a server from inside"));
    provider.inside().ok_or_else(none)
}

/// Said when the program that ends a machine was gone and runs again.
pub(crate) fn started_again(server: &RecordId) -> String {
    format!(
        "the program that ends server {server} was gone. It was started again and has proved its end"
    )
}

/// The refusal for work on a machine whose end is not certain any more.
pub(crate) fn no_end(server: &RecordId, why: &str) -> Refusal {
    Refusal::new(
        Cause::EndNotProved,
        format!("Nothing ran on server {server}, because its end is not certain: {why}"),
        format!("Try again. If it stays, end it now, or it may use up money: anyrig down {server}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wrong clock, a program that cannot end anything and one that still goes by the old end are no proof.
    #[test]
    fn only_a_whole_proof_is_an_end() {
        let now: Timestamp = "2026-01-01T00:00:00Z".parse().expect("a time");
        let good = || Contact {
            folder: "/work/.anyrig".to_owned(),
            whose: Whose::Nobodys,
            clock: now,
            end: Some(1_767_240_000),
            seen: Some(1_767_240_000),
            runs: Ok(()),
            was_running: None,
            test: Some(0),
        };
        let end = |contact: Contact| end_of(&contact, now, now);
        assert_eq!(end(good()).map(Timestamp::as_second), Ok(1_767_240_000));
        let bad: [fn(&mut Contact); 7] = [
            |one| one.runs = Err("gone".to_owned()),
            |one| one.clock += SignedDuration::from_secs(61),
            |one| one.clock -= SignedDuration::from_secs(61),
            |one| one.test = Some(1),
            |one| one.test = None,
            |one| one.end = None,
            |one| one.seen = Some(1),
        ];
        for (at, change) in bad.into_iter().enumerate() {
            let mut contact = good();
            change(&mut contact);
            assert!(end(contact).is_err(), "{at}");
        }
    }
}
